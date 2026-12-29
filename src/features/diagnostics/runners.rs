use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

use crate::features::blockchain::analyzer as web3_analyzer;
use crate::features::diagnostics::{Diagnostic, Severity};
use crate::shared::path::binary_exists;

/// Dispatches fast language-appropriate linters (Bun/Oxlint/Biome/TSC, Cargo/Clippy, Go, Forge, JSON)
/// plus instant Solana/Anchor & Solidity security rules when Blockchain Mode is active.
pub fn run_linters(
    workspace_root: &Path,
    active_file: &Path,
    installed_linters: &[String],
    blockchain_mode: bool,
) -> (String, Vec<Diagnostic>) {
    let ext = active_file
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    let (mut label, mut diags) = match ext.as_str() {
        "rs" => run_rust_linter(workspace_root, active_file, installed_linters),
        "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs" => {
            run_js_ts_linters(workspace_root, active_file, installed_linters)
        }
        "go" => run_go_linter(workspace_root, active_file),
        "sol" => run_solidity_linter(workspace_root, active_file),
        "json" => run_json_linter(active_file),
        _ => (String::new(), Vec::new()),
    };

    if blockchain_mode
        && (ext == "rs" || ext == "sol")
        && let Ok(content) = fs::read_to_string(active_file)
    {
        let (findings, _) = web3_analyzer::analyze_source(active_file, &content);
        if !findings.is_empty() {
            if label.is_empty() {
                label = "web3-shield".to_string();
            } else {
                label = format!("{label} + web3-shield");
            }
            diags.extend(findings.iter().map(|f| f.to_diagnostic()));
        }
    }

    (label, diags)
}

fn find_nearest_ancestor(start: &Path, marker: &str) -> Option<PathBuf> {
    let mut current = if start.is_dir() {
        Some(start)
    } else {
        start.parent()
    };
    while let Some(dir) = current {
        if dir.join(marker).exists() {
            return Some(dir.to_path_buf());
        }
        current = dir.parent();
    }
    None
}

// ============================================================================
// Rust: cargo check / clippy (--message-format=json)
// ============================================================================
fn run_rust_linter(
    workspace_root: &Path,
    active_file: &Path,
    installed_linters: &[String],
) -> (String, Vec<Diagnostic>) {
    let project_dir = find_nearest_ancestor(active_file, "Cargo.toml")
        .unwrap_or_else(|| workspace_root.to_path_buf());
    if !project_dir.join("Cargo.toml").exists() {
        return (String::new(), Vec::new());
    }

    let use_clippy = installed_linters
        .iter()
        .any(|l| l.contains("clippy") || l.contains("rust-analyzer"));
    let subcmd = if use_clippy { "clippy" } else { "check" };

    let Ok(output) = Command::new("cargo")
        .args([subcmd, "--message-format=json", "--quiet"])
        .current_dir(&project_dir)
        .output()
    else {
        return (String::new(), Vec::new());
    };

    let mut diags = Vec::new();
    let stdout = String::from_utf8_lossy(&output.stdout);
    for line in stdout.lines() {
        let Ok(val) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if val.get("reason").and_then(Value::as_str) != Some("compiler-message") {
            continue;
        }
        let Some(msg_obj) = val.get("message") else {
            continue;
        };
        let level = msg_obj.get("level").and_then(Value::as_str).unwrap_or("");
        let severity = match level {
            "error" | "error: internal compiler error" => Severity::Error,
            "warning" => Severity::Warning,
            _ => continue,
        };
        let message = msg_obj
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let code = msg_obj
            .get("code")
            .and_then(|c| c.get("code"))
            .and_then(Value::as_str)
            .map(ToString::to_string);

        let Some(spans) = msg_obj.get("spans").and_then(Value::as_array) else {
            continue;
        };
        let primary = spans
            .iter()
            .find(|s| s.get("is_primary").and_then(Value::as_bool) == Some(true))
            .or_else(|| spans.first());

        if let Some(span) = primary {
            let Some(file_name) = span.get("file_name").and_then(Value::as_str) else {
                continue;
            };
            let line_num = span.get("line_start").and_then(Value::as_u64).unwrap_or(1) as usize;
            let col_num = span
                .get("column_start")
                .and_then(Value::as_u64)
                .unwrap_or(1) as usize;
            let abs = project_dir.join(file_name);
            diags.push(Diagnostic {
                path: abs,
                line: line_num.saturating_sub(1),
                col: col_num.saturating_sub(1),
                severity,
                source: format!("cargo {subcmd}"),
                code,
                message,
            });
        }
    }

    (format!("cargo {subcmd}"), diags)
}

// ============================================================================
// TypeScript / JavaScript / Next.js (powered by Bun + Oxlint / Biome / TSC / ESLint)
// ============================================================================
fn run_js_ts_linters(
    workspace_root: &Path,
    active_file: &Path,
    installed_linters: &[String],
) -> (String, Vec<Diagnostic>) {
    let project_dir = find_nearest_ancestor(active_file, "package.json")
        .or_else(|| find_nearest_ancestor(active_file, "tsconfig.json"))
        .unwrap_or_else(|| workspace_root.to_path_buf());

    let mut labels: Vec<String> = Vec::new();
    let mut diags: Vec<Diagnostic> = Vec::new();

    // 1. Biome (super-fast Rust linter/formatter — local, global, or project config).
    let mut ran_fast_linter = false;
    let has_biome_cfg =
        project_dir.join("biome.json").exists() || project_dir.join("biome.jsonc").exists();
    let want_biome = has_biome_cfg
        || binary_exists("biome")
        || installed_linters.iter().any(|l| l.contains("biome"));

    if want_biome && let Some(found) = run_biome(&project_dir, active_file) {
        ran_fast_linter = true;
        labels.push("biome".to_string());
        diags.extend(found);
    }

    // 2. Oxlint (ultra-fast JS/TS/React/Next.js linter in Rust, runs smoothly via Bun).
    let want_oxlint =
        binary_exists("oxlint") || installed_linters.iter().any(|l| l.contains("oxlint"));
    if want_oxlint && let Some(found) = run_oxlint(&project_dir, active_file) {
        ran_fast_linter = true;
        labels.push("oxlint".to_string());
        diags.extend(found);
    }

    // 3. TypeScript type-checker (`tsc --noEmit` when tsconfig.json is present).
    if project_dir.join("tsconfig.json").exists()
        && let Some(found) = run_tsc(&project_dir)
    {
        labels.push("tsc".to_string());
        diags.extend(found);
    }

    // 4. ESLint runs alongside `tsc` (Expo / React Hooks rules) when neither Biome nor Oxlint ran.
    let has_eslint_cfg = project_dir.join("eslint.config.mjs").exists()
        || project_dir.join("eslint.config.js").exists()
        || project_dir.join("eslint.config.ts").exists()
        || project_dir.join(".eslintrc.json").exists()
        || project_dir.join(".eslintrc.js").exists();
    let want_eslint = has_eslint_cfg || installed_linters.iter().any(|l| l.contains("eslint"));
    if !ran_fast_linter
        && want_eslint
        && let Some(found) = run_eslint(&project_dir, active_file)
    {
        labels.push("eslint".to_string());
        diags.extend(found);
    }

    // 5. Bun instant syntax/transpile check (sub-10ms, works even on standalone TS/JSX files!).
    if labels.is_empty() && binary_exists("bun") {
        let found = run_bun_syntax_check(&project_dir, active_file);
        labels.push("bun".to_string());
        diags.extend(found);
    }

    (labels.join(" + "), diags)
}

fn run_biome(project_dir: &Path, file: &Path) -> Option<Vec<Diagnostic>> {
    let local_bin = project_dir.join("node_modules/.bin/biome");
    let output = if local_bin.exists() {
        Command::new(local_bin)
            .args(["check", "--reporter=json"])
            .arg(file)
            .current_dir(project_dir)
            .output()
            .ok()?
    } else if binary_exists("biome") {
        Command::new("biome")
            .args(["check", "--reporter=json"])
            .arg(file)
            .current_dir(project_dir)
            .output()
            .ok()?
    } else {
        return None;
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
    let val = serde_json::from_str::<Value>(&stdout).ok()?;
    let arr = val.get("diagnostics").and_then(Value::as_array)?;
    let source_text = fs::read_to_string(file).unwrap_or_default();
    let mut out = Vec::new();

    for item in arr {
        let sev = match item.get("severity").and_then(Value::as_str).unwrap_or("") {
            "error" | "fatal" => Severity::Error,
            "warning" => Severity::Warning,
            _ => Severity::Info,
        };
        let message = item
            .get("description")
            .and_then(Value::as_str)
            .or_else(|| item.get("message").and_then(Value::as_str))
            .unwrap_or("Biome diagnostic")
            .to_string();
        let code = item
            .get("category")
            .and_then(Value::as_str)
            .map(ToString::to_string);

        let byte_offset = item
            .get("location")
            .and_then(|l| l.get("span"))
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(Value::as_u64)
            .unwrap_or(0) as usize;
        let (line, col) = byte_offset_to_line_col(&source_text, byte_offset);

        out.push(Diagnostic {
            path: file.to_path_buf(),
            line,
            col,
            severity: sev,
            source: "biome".to_string(),
            code,
            message,
        });
    }
    Some(out)
}

fn run_oxlint(project_dir: &Path, file: &Path) -> Option<Vec<Diagnostic>> {
    let local_bin = project_dir.join("node_modules/.bin/oxlint");
    let output = if local_bin.exists() {
        Command::new(local_bin)
            .args(["--format=json"])
            .arg(file)
            .current_dir(project_dir)
            .output()
            .ok()?
    } else if binary_exists("oxlint") {
        Command::new("oxlint")
            .args(["--format=json"])
            .arg(file)
            .current_dir(project_dir)
            .output()
            .ok()?
    } else {
        return None;
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
    let val = serde_json::from_str::<Value>(&stdout).ok()?;
    let arr = val.get("diagnostics").and_then(Value::as_array)?;
    let mut out = Vec::new();

    for item in arr {
        let sev = match item.get("severity").and_then(Value::as_str).unwrap_or("") {
            "error" => Severity::Error,
            _ => Severity::Warning,
        };
        let message = item
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("oxlint issue")
            .to_string();
        let code = item
            .get("code")
            .and_then(Value::as_str)
            .map(ToString::to_string);

        let span = item
            .get("labels")
            .and_then(Value::as_array)
            .and_then(|l| l.first())
            .and_then(|l| l.get("span"));
        let line = span
            .and_then(|s| s.get("line"))
            .and_then(Value::as_u64)
            .unwrap_or(1) as usize;
        let col = span
            .and_then(|s| s.get("column"))
            .and_then(Value::as_u64)
            .unwrap_or(1) as usize;

        out.push(Diagnostic {
            path: file.to_path_buf(),
            line: line.saturating_sub(1),
            col: col.saturating_sub(1),
            severity: sev,
            source: "oxlint".to_string(),
            code,
            message,
        });
    }
    Some(out)
}

fn run_tsc(project_dir: &Path) -> Option<Vec<Diagnostic>> {
    let local_tsc = project_dir.join("node_modules/.bin/tsc");
    let output = if local_tsc.exists() {
        Command::new(local_tsc)
            .args(["--noEmit", "--pretty", "false"])
            .current_dir(project_dir)
            .output()
            .ok()?
    } else if binary_exists("tsc") {
        Command::new("tsc")
            .args(["--noEmit", "--pretty", "false"])
            .current_dir(project_dir)
            .output()
            .ok()?
    } else {
        return None;
    };

    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let mut out = Vec::new();
    for line in combined.lines() {
        // Format: `src/app.ts(12,5): error TS2322: Type 'number' is not assignable...`
        if let Some((loc, rest)) = line.split_once("): ")
            && let Some((file_part, coords)) = loc.rsplit_once('(')
            && let Some((ln_s, col_s)) = coords.split_once(',')
            && let (Ok(ln), Ok(col)) = (ln_s.parse::<usize>(), col_s.parse::<usize>())
        {
            let severity = if rest.starts_with("error") {
                Severity::Error
            } else {
                Severity::Warning
            };
            let (code, message) = if let Some((prefix, msg)) = rest.split_once(": ") {
                let code_tok = prefix.split_whitespace().nth(1).map(ToString::to_string);
                (code_tok, msg.to_string())
            } else {
                (None, rest.to_string())
            };
            out.push(Diagnostic {
                path: project_dir.join(file_part.trim()),
                line: ln.saturating_sub(1),
                col: col.saturating_sub(1),
                severity,
                source: "tsc".to_string(),
                code,
                message,
            });
        }
    }
    Some(out)
}

fn run_eslint(project_dir: &Path, file: &Path) -> Option<Vec<Diagnostic>> {
    let local_bin = project_dir.join("node_modules/.bin/eslint");
    let output = if local_bin.exists() {
        Command::new(local_bin)
            .args(["--format=json"])
            .arg(file)
            .current_dir(project_dir)
            .output()
            .ok()?
    } else if binary_exists("eslint") {
        Command::new("eslint")
            .args(["--format=json"])
            .arg(file)
            .current_dir(project_dir)
            .output()
            .ok()?
    } else {
        return None;
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
    let arr = serde_json::from_str::<Vec<Value>>(&stdout).ok()?;
    let mut out = Vec::new();
    for file_res in arr {
        let fpath = file_res
            .get("filePath")
            .and_then(Value::as_str)
            .map(PathBuf::from)
            .unwrap_or_else(|| file.to_path_buf());
        let Some(msgs) = file_res.get("messages").and_then(Value::as_array) else {
            continue;
        };
        for m in msgs {
            let sev = if m.get("severity").and_then(Value::as_u64) == Some(2) {
                Severity::Error
            } else {
                Severity::Warning
            };
            let line = m.get("line").and_then(Value::as_u64).unwrap_or(1) as usize;
            let col = m.get("column").and_then(Value::as_u64).unwrap_or(1) as usize;
            let code = m
                .get("ruleId")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            let message = m
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("ESLint issue")
                .to_string();
            out.push(Diagnostic {
                path: fpath.clone(),
                line: line.saturating_sub(1),
                col: col.saturating_sub(1),
                severity: sev,
                source: "eslint".to_string(),
                code,
                message,
            });
        }
    }
    Some(out)
}

fn run_bun_syntax_check(project_dir: &Path, file: &Path) -> Vec<Diagnostic> {
    let Ok(output) = Command::new("bun")
        .args(["build", "--no-bundle"])
        .arg(file)
        .current_dir(project_dir)
        .output()
    else {
        return Vec::new();
    };
    if output.status.success() {
        return Vec::new();
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let mut out = Vec::new();
    let mut pending_msg: Option<String> = None;

    for raw in stderr.lines() {
        let line = raw.trim();
        if let Some(rest) = line.strip_prefix("error:") {
            pending_msg = Some(rest.trim().to_string());
        } else if let Some(loc) = line.strip_prefix("at ") {
            // Format: `at /path/file.ts:14:9`
            let parts: Vec<&str> = loc.rsplitn(3, ':').collect();
            if parts.len() == 3
                && let (Ok(col), Ok(ln)) = (parts[0].parse::<usize>(), parts[1].parse::<usize>())
            {
                let msg = pending_msg
                    .take()
                    .unwrap_or_else(|| "Syntax error".to_string());
                out.push(Diagnostic {
                    path: PathBuf::from(parts[2]),
                    line: ln.saturating_sub(1),
                    col: col.saturating_sub(1),
                    severity: Severity::Error,
                    source: "bun".to_string(),
                    code: None,
                    message: msg,
                });
            }
        }
    }
    out
}

// ============================================================================
// Go: golangci-lint / go vet
// ============================================================================
fn run_go_linter(workspace_root: &Path, active_file: &Path) -> (String, Vec<Diagnostic>) {
    let project_dir = find_nearest_ancestor(active_file, "go.mod")
        .unwrap_or_else(|| workspace_root.to_path_buf());

    if binary_exists("golangci-lint")
        && let Ok(output) = Command::new("golangci-lint")
            .args(["run", "--out-format=json"])
            .current_dir(&project_dir)
            .output()
    {
        let stdout = String::from_utf8_lossy(&output.stdout);
        if let Ok(val) = serde_json::from_str::<Value>(&stdout)
            && let Some(issues) = val.get("Issues").and_then(Value::as_array)
        {
            let mut diags = Vec::new();
            for issue in issues {
                let Some(pos) = issue.get("Pos") else {
                    continue;
                };
                let fname = pos.get("Filename").and_then(Value::as_str).unwrap_or("");
                let ln = pos.get("Line").and_then(Value::as_u64).unwrap_or(1) as usize;
                let col = pos.get("Column").and_then(Value::as_u64).unwrap_or(1) as usize;
                let msg = issue
                    .get("Text")
                    .and_then(Value::as_str)
                    .unwrap_or("Go lint issue")
                    .to_string();
                let linter = issue
                    .get("FromLinter")
                    .and_then(Value::as_str)
                    .map(ToString::to_string);
                diags.push(Diagnostic {
                    path: project_dir.join(fname),
                    line: ln.saturating_sub(1),
                    col: col.saturating_sub(1),
                    severity: Severity::Warning,
                    source: "golangci-lint".to_string(),
                    code: linter,
                    message: msg,
                });
            }
            return ("golangci-lint".to_string(), diags);
        }
    }

    if !binary_exists("go") {
        return (String::new(), Vec::new());
    }
    let Ok(output) = Command::new("go")
        .args(["vet", "./..."])
        .current_dir(&project_dir)
        .output()
    else {
        return (String::new(), Vec::new());
    };

    let stderr = String::from_utf8_lossy(&output.stderr);
    let mut diags = Vec::new();
    for line in stderr.lines() {
        // Format: `./main.go:15:2: unreachable code`
        let parts: Vec<&str> = line.splitn(4, ':').collect();
        if parts.len() == 4
            && let (Ok(ln), Ok(col)) = (
                parts[1].trim().parse::<usize>(),
                parts[2].trim().parse::<usize>(),
            )
        {
            diags.push(Diagnostic {
                path: project_dir.join(parts[0].trim()),
                line: ln.saturating_sub(1),
                col: col.saturating_sub(1),
                severity: Severity::Error,
                source: "go vet".to_string(),
                code: None,
                message: parts[3].trim().to_string(),
            });
        }
    }
    ("go vet".to_string(), diags)
}

// ============================================================================
// Solidity: Foundry (`forge build`)
// ============================================================================
fn run_solidity_linter(workspace_root: &Path, active_file: &Path) -> (String, Vec<Diagnostic>) {
    let project_dir = find_nearest_ancestor(active_file, "foundry.toml")
        .unwrap_or_else(|| workspace_root.to_path_buf());
    if !project_dir.join("foundry.toml").exists() || !binary_exists("forge") {
        return (String::new(), Vec::new());
    }

    let Ok(output) = Command::new("forge")
        .args(["build", "--format-json"])
        .current_dir(&project_dir)
        .output()
    else {
        return (String::new(), Vec::new());
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut diags = Vec::new();
    if let Ok(val) = serde_json::from_str::<Value>(&stdout)
        && let Some(errors) = val.get("errors").and_then(Value::as_array)
    {
        for err in errors {
            let sev = match err.get("severity").and_then(Value::as_str).unwrap_or("") {
                "error" => Severity::Error,
                "warning" => Severity::Warning,
                _ => Severity::Info,
            };
            let message = err
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("Solidity diagnostic")
                .to_string();
            let code = err
                .get("errorCode")
                .and_then(Value::as_str)
                .map(ToString::to_string);
            let Some(loc) = err.get("sourceLocation") else {
                continue;
            };
            let Some(file_rel) = loc.get("file").and_then(Value::as_str) else {
                continue;
            };
            let start = loc.get("start").and_then(Value::as_i64).unwrap_or(0).max(0) as usize;
            let abs = project_dir.join(file_rel);
            let text = fs::read_to_string(&abs).unwrap_or_default();
            let (line, col) = byte_offset_to_line_col(&text, start);
            diags.push(Diagnostic {
                path: abs,
                line,
                col,
                severity: sev,
                source: "forge".to_string(),
                code,
                message,
            });
        }
    }
    ("forge".to_string(), diags)
}

// ============================================================================
// JSON: Instant in-process validation via serde_json
// ============================================================================
fn run_json_linter(active_file: &Path) -> (String, Vec<Diagnostic>) {
    let Ok(content) = fs::read_to_string(active_file) else {
        return (String::new(), Vec::new());
    };
    let mut diags = Vec::new();
    if let Err(err) = serde_json::from_str::<Value>(&content) {
        diags.push(Diagnostic {
            path: active_file.to_path_buf(),
            line: err.line().saturating_sub(1),
            col: err.column().saturating_sub(1),
            severity: Severity::Error,
            source: "json".to_string(),
            code: None,
            message: err.to_string(),
        });
    }
    ("json".to_string(), diags)
}

/// Formats `content` using Biome, Prettier, or `rustfmt` depending on file extension and project tooling.
pub fn format_document_content(
    workspace_root: &Path,
    active_file: &Path,
    content: &str,
    installed_linters: &[String],
) -> Option<(&'static str, String)> {
    let ext = active_file
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();

    match ext.as_str() {
        "rs" => {
            if !binary_exists("rustfmt") {
                return None;
            }
            let out =
                run_stdin_formatter("rustfmt", &["--edition", "2024"], workspace_root, content)?;
            Some(("rustfmt", out))
        }
        "ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs" | "json" | "jsonc" | "css" => {
            let project_dir = find_nearest_ancestor(active_file, "package.json")
                .or_else(|| find_nearest_ancestor(active_file, "tsconfig.json"))
                .unwrap_or_else(|| workspace_root.to_path_buf());
            let file_arg = active_file.to_string_lossy();

            let has_biome_cfg =
                project_dir.join("biome.json").exists() || project_dir.join("biome.jsonc").exists();
            let want_biome = has_biome_cfg || installed_linters.iter().any(|l| l.contains("biome"));
            if want_biome {
                let local_biome = project_dir.join("node_modules/.bin/biome");
                let bin = if local_biome.exists() {
                    Some(local_biome.to_string_lossy().into_owned())
                } else if binary_exists("biome") {
                    Some("biome".to_string())
                } else {
                    None
                };
                if let Some(bin_name) = bin
                    && let Some(out) = run_stdin_formatter(
                        &bin_name,
                        &["format", "--stdin-file-path", &file_arg],
                        &project_dir,
                        content,
                    )
                {
                    return Some(("biome", out));
                }
            }

            let has_prettier_cfg = project_dir.join(".prettierrc").exists()
                || project_dir.join(".prettierrc.json").exists()
                || project_dir.join(".prettierrc.js").exists()
                || project_dir.join("prettier.config.js").exists()
                || project_dir.join("prettier.config.mjs").exists();
            let local_prettier = project_dir.join("node_modules/.bin/prettier");
            let want_prettier = has_prettier_cfg
                || local_prettier.exists()
                || installed_linters.iter().any(|l| l.contains("prettier"))
                || binary_exists("prettier");
            if want_prettier {
                let bin = if local_prettier.exists() {
                    Some(local_prettier.to_string_lossy().into_owned())
                } else if binary_exists("prettier") {
                    Some("prettier".to_string())
                } else {
                    None
                };
                if let Some(bin_name) = bin
                    && let Some(out) = run_stdin_formatter(
                        &bin_name,
                        &["--stdin-filepath", &file_arg],
                        &project_dir,
                        content,
                    )
                {
                    return Some(("prettier", out));
                }
            }
            None
        }
        _ => None,
    }
}

fn run_stdin_formatter(bin: &str, args: &[&str], cwd: &Path, input: &str) -> Option<String> {
    let mut child = Command::new(bin)
        .args(args)
        .current_dir(cwd)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input.as_bytes());
    }
    let output = child.wait_with_output().ok()?;
    if !output.status.success() {
        return None;
    }
    let formatted = String::from_utf8(output.stdout).ok()?;
    if formatted.is_empty() {
        None
    } else {
        Some(formatted)
    }
}

fn byte_offset_to_line_col(text: &str, byte_offset: usize) -> (usize, usize) {
    let clamped = byte_offset.min(text.len());
    let mut line = 0usize;
    let mut col = 0usize;
    for (idx, ch) in text.char_indices() {
        if idx >= clamped {
            break;
        }
        if ch == '\n' {
            line += 1;
            col = 0;
        } else {
            col += 1;
        }
    }
    (line, col)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_byte_offsets_accurately() {
        let sample = "line1\n  line2\nline3";
        assert_eq!(byte_offset_to_line_col(sample, 0), (0, 0));
        assert_eq!(byte_offset_to_line_col(sample, 8), (1, 2));
    }
}

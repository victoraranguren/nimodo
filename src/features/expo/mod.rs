use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::features::diagnostics::{Diagnostic, Severity};
use crate::shared::path::binary_exists;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExpoRoute {
    pub route: String,
    pub file_path: PathBuf,
    pub rel_path: String,
    pub is_layout: bool,
}

/// Returns `true` when `workspace_root` looks like an Expo / React Native project.
pub fn is_expo_project(workspace_root: &Path) -> bool {
    for cfg in [
        "app.json",
        "app.config.ts",
        "app.config.js",
        "app.config.mjs",
    ] {
        if workspace_root.join(cfg).exists() {
            return true;
        }
    }
    if let Ok(raw) = fs::read_to_string(workspace_root.join("package.json")) {
        return raw.contains("\"expo\"") || raw.contains("\"expo-router\"");
    }
    false
}

/// Chooses `bunx` when the project uses Bun lockfiles, otherwise `npx`.
pub fn detect_expo_runner(workspace_root: &Path) -> &'static str {
    if (workspace_root.join("bun.lock").exists() || workspace_root.join("bun.lockb").exists())
        && binary_exists("bunx")
    {
        "bunx"
    } else {
        "npx"
    }
}

/// Scans `src/app/` or `app/` for Expo Router route files (`_layout`, `index`, `(tabs)`, `[id]`).
pub fn scan_expo_routes(workspace_root: &Path) -> Vec<ExpoRoute> {
    let app_dir = if workspace_root.join("src/app").is_dir() {
        workspace_root.join("src/app")
    } else if workspace_root.join("app").is_dir() {
        workspace_root.join("app")
    } else {
        return Vec::new();
    };

    let mut routes = Vec::new();
    collect_routes(&app_dir, &app_dir, workspace_root, &mut routes);
    routes.sort_by(|a, b| a.route.cmp(&b.route));
    routes
}

fn collect_routes(dir: &Path, app_root: &Path, workspace_root: &Path, out: &mut Vec<ExpoRoute>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name == "node_modules" {
            continue;
        }
        if path.is_dir() {
            collect_routes(&path, app_root, workspace_root, out);
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !matches!(ext.as_str(), "tsx" | "ts" | "jsx" | "js") {
            continue;
        }
        let Ok(rel_to_app) = path.strip_prefix(app_root) else {
            continue;
        };
        let rel_path = path
            .strip_prefix(workspace_root)
            .unwrap_or(rel_to_app)
            .to_string_lossy()
            .replace('\\', "/");
        let stem_rel = rel_to_app
            .with_extension("")
            .to_string_lossy()
            .replace('\\', "/");
        let is_layout = path
            .file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(|s| s == "_layout");

        let route = if stem_rel == "index" {
            "/".to_string()
        } else if let Some(prefix) = stem_rel.strip_suffix("/index") {
            format!("/{prefix}")
        } else {
            format!("/{stem_rel}")
        };

        out.push(ExpoRoute {
            route,
            file_path: path,
            rel_path,
            is_layout,
        });
    }
}

/// Runs `expo-doctor` and parses reported errors/warnings into Problems panel diagnostics.
pub fn run_expo_doctor(workspace_root: &Path) -> Vec<Diagnostic> {
    let runner = detect_expo_runner(workspace_root);
    let target_file = if workspace_root.join("app.json").exists() {
        workspace_root.join("app.json")
    } else {
        workspace_root.join("package.json")
    };

    let Ok(output) = Command::new(runner)
        .args(["expo-doctor"])
        .current_dir(workspace_root)
        .output()
    else {
        return vec![Diagnostic {
            path: target_file,
            line: 0,
            col: 0,
            severity: Severity::Warning,
            source: "expo-doctor".to_string(),
            code: None,
            message: format!("Failed to invoke `{runner} expo-doctor`"),
        }];
    };

    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let mut diags = Vec::new();
    for raw in combined.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let severity = if line.starts_with('✖')
            || line.starts_with('×')
            || line.starts_with("Error:")
            || line.starts_with("ERROR")
        {
            Severity::Error
        } else if line.starts_with('⚠') || line.starts_with("Warning:") {
            Severity::Warning
        } else {
            continue;
        };
        diags.push(Diagnostic {
            path: target_file.clone(),
            line: 0,
            col: 0,
            severity,
            source: "expo-doctor".to_string(),
            code: None,
            message: line.to_string(),
        });
    }

    if diags.is_empty() && !output.status.success() {
        diags.push(Diagnostic {
            path: target_file,
            line: 0,
            col: 0,
            severity: Severity::Error,
            source: "expo-doctor".to_string(),
            code: None,
            message: "expo-doctor exited with errors (run `expo-doctor` in terminal for details)"
                .to_string(),
        });
    }

    diags
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_expo_project_and_scans_expo_router_routes() {
        let dir = std::env::temp_dir().join(format!("nimodo_expo_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src/app/(tabs)")).expect("mkdir tabs");
        fs::create_dir_all(dir.join("src/app/cars")).expect("mkdir cars");

        fs::write(
            dir.join("package.json"),
            r#"{"name":"autovia","dependencies":{"expo":"~53.0.0","expo-router":"~5.0.0"}}"#,
        )
        .expect("write package.json");
        fs::write(
            dir.join("src/app/_layout.tsx"),
            "export default () => null;",
        )
        .expect("write layout");
        fs::write(dir.join("src/app/index.tsx"), "export default () => null;")
            .expect("write index");
        fs::write(
            dir.join("src/app/(tabs)/explore.tsx"),
            "export default () => null;",
        )
        .expect("write explore");
        fs::write(
            dir.join("src/app/cars/[id].tsx"),
            "export default () => null;",
        )
        .expect("write detail");

        assert!(is_expo_project(&dir));
        let routes = scan_expo_routes(&dir);
        let summary: Vec<(&str, bool)> = routes
            .iter()
            .map(|r| (r.route.as_str(), r.is_layout))
            .collect();
        assert_eq!(
            summary,
            vec![
                ("/", false),
                ("/(tabs)/explore", false),
                ("/_layout", true),
                ("/cars/[id]", false),
            ]
        );

        let _ = fs::remove_dir_all(&dir);
    }
}

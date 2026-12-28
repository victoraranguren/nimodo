use std::collections::HashMap;
use std::path::Path;

use serde::Serialize;

/// Parsed real gas consumption metric from `forge test --gas-report`.
#[derive(Debug, Clone, Serialize)]
pub struct GasMetric {
    pub function_name: String,
    pub min_gas: u64,
    pub avg_gas: u64,
    pub max_gas: u64,
    pub calls: u64,
}

/// Detected Web3 test target at the cursor position ready to launch in a dedicated terminal session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Web3TestTarget {
    pub runner_alias: &'static str, // "forge" | "anchor" | "cargo-test"
    pub label: String,
    pub command: String,
    pub is_forge: bool,
}

/// Inspects the current file around `cursor_line` and builds the exact filtered Web3 test command
/// for Foundry (`forge test --match-test ...`), Anchor TypeScript (`anchor test -- --grep ...`),
/// or Rust unit tests (`cargo test <fn> -- --nocapture`).
pub fn detect_test_at_cursor(
    path: &Path,
    lines: &[String],
    cursor_line: usize,
) -> Option<Web3TestTarget> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    let clamped = cursor_line.min(lines.len().saturating_sub(1));

    match ext.as_str() {
        "sol" => {
            // Search upward from cursor for `function test...(` or `function invariant...(`.
            for i in (0..=clamped).rev() {
                let t = lines[i].trim();
                if let Some(rest) = t.strip_prefix("function ") {
                    let name: String = rest
                        .chars()
                        .take_while(|c| c.is_alphanumeric() || *c == '_')
                        .collect();
                    if name.starts_with("test") || name.starts_with("invariant") {
                        return Some(Web3TestTarget {
                            runner_alias: "forge",
                            label: format!("Forge Test: {name}"),
                            command: format!("forge test --match-test {name} -vvv --gas-report"),
                            is_forge: true,
                        });
                    }
                }
            }
            // Fallback: run entire contract's Foundry tests with gas report.
            Some(Web3TestTarget {
                runner_alias: "forge",
                label: "Forge Test Suite (--gas-report)".to_string(),
                command: "forge test -vvv --gas-report".to_string(),
                is_forge: true,
            })
        }
        "rs" => {
            for i in (0..=clamped).rev() {
                let t = lines[i].trim();
                if let Some(rest) = t
                    .strip_prefix("fn ")
                    .or_else(|| t.strip_prefix("pub fn "))
                    .or_else(|| t.strip_prefix("async fn "))
                {
                    let name: String = rest
                        .chars()
                        .take_while(|c| c.is_alphanumeric() || *c == '_')
                        .collect();
                    let has_test_attr = (i.saturating_sub(3)..i).any(|k| {
                        let a = lines[k].trim();
                        a.contains("#[test]") || a.contains("#[tokio::test]")
                    });
                    if has_test_attr && !name.is_empty() {
                        return Some(Web3TestTarget {
                            runner_alias: "cargo-test",
                            label: format!("Cargo Test: {name}"),
                            command: format!("cargo test {name} -- --nocapture"),
                            is_forge: false,
                        });
                    }
                }
            }
            Some(Web3TestTarget {
                runner_alias: "anchor",
                label: "Anchor Test Suite".to_string(),
                command: "anchor test".to_string(),
                is_forge: false,
            })
        }
        "ts" | "js" | "mts" | "mjs" => {
            for i in (0..=clamped).rev() {
                let t = lines[i].trim();
                if let Some(desc) = extract_js_test_title(t) {
                    let safe = desc.replace('"', "\\\"");
                    return Some(Web3TestTarget {
                        runner_alias: "anchor",
                        label: format!("Anchor Test: {desc}"),
                        command: format!("anchor test -- --grep \"{safe}\""),
                        is_forge: false,
                    });
                }
            }
            Some(Web3TestTarget {
                runner_alias: "anchor",
                label: "Anchor Test Suite".to_string(),
                command: "anchor test".to_string(),
                is_forge: false,
            })
        }
        _ => None,
    }
}

fn extract_js_test_title(line: &str) -> Option<String> {
    for prefix in ["it(", "test(", "it.only(", "test.only("] {
        if let Some(rest) = line.strip_prefix(prefix) {
            let trimmed = rest.trim();
            let quote = trimmed.chars().next()?;
            if quote == '"' || quote == '\'' || quote == '`' {
                let after = &trimmed[1..];
                let end = after.find(quote)?;
                let title = after[..end].trim();
                if !title.is_empty() {
                    return Some(title.to_string());
                }
            }
        }
    }
    None
}

/// Parses Foundry `forge test --gas-report` ASCII tables into per-function `GasMetric`s.
/// Example row: `| withdraw | 28410 | 42180 | 42180 | 51900 | 4 |`
pub fn parse_forge_gas_report(output: &str) -> HashMap<String, GasMetric> {
    let mut metrics = HashMap::new();
    for line in output.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('|') || !trimmed.ends_with('|') {
            continue;
        }
        let cols: Vec<&str> = trimmed
            .trim_matches('|')
            .split('|')
            .map(str::trim)
            .collect();
        if cols.len() != 6 {
            continue;
        }
        let fn_name = cols[0];
        if fn_name.is_empty()
            || fn_name.eq_ignore_ascii_case("function name")
            || fn_name.starts_with('-')
            || fn_name.starts_with('=')
        {
            continue;
        }
        let Ok(min_gas) = cols[1].replace(',', "").parse::<u64>() else {
            continue;
        };
        let Ok(avg_gas) = cols[2].replace(',', "").parse::<u64>() else {
            continue;
        };
        let Ok(max_gas) = cols[4].replace(',', "").parse::<u64>() else {
            continue;
        };
        let Ok(calls) = cols[5].replace(',', "").parse::<u64>() else {
            continue;
        };
        metrics.insert(
            fn_name.to_string(),
            GasMetric {
                function_name: fn_name.to_string(),
                min_gas,
                avg_gas,
                max_gas,
                calls,
            },
        );
    }
    metrics
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn detects_foundry_test_and_parses_gas_report_table() {
        let lines: Vec<String> = vec![
            "contract VaultTest is Test {".into(),
            "    function testWithdraw() public {".into(),
            "        vault.withdraw(100);".into(),
            "    }".into(),
            "}".into(),
        ];
        let target =
            detect_test_at_cursor(&PathBuf::from("test/Vault.t.sol"), &lines, 2).expect("target");
        assert_eq!(target.runner_alias, "forge");
        assert_eq!(
            target.command,
            "forge test --match-test testWithdraw -vvv --gas-report"
        );

        let report = r#"
| Function Name | min   | avg   | median | max   | # calls |
|---------------|-------|-------|--------|-------|---------|
| deposit       | 24100 | 31200 | 31200  | 44500 | 3       |
| withdraw      | 28410 | 42180 | 42180  | 51900 | 4       |
"#;
        let parsed = parse_forge_gas_report(report);
        assert_eq!(parsed["withdraw"].avg_gas, 42_180);
        assert_eq!(parsed["withdraw"].max_gas, 51_900);
        assert_eq!(parsed["deposit"].calls, 3);
    }
}

pub mod analyzer;
pub mod view;

use std::fs;
use std::path::{Path, PathBuf};

use ignore::WalkBuilder;
use serde::Serialize;

use crate::features::diagnostics::{Diagnostic, Severity};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkbenchMode {
    Standard,
    Blockchain,
}

impl WorkbenchMode {
    pub fn toggle(self) -> Self {
        match self {
            Self::Standard => Self::Blockchain,
            Self::Blockchain => Self::Standard,
        }
    }

    pub fn pill(self) -> &'static str {
        match self {
            Self::Standard => "STD",
            Self::Blockchain => "WEB3",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Standard => "Standard Mode",
            Self::Blockchain => "Blockchain Mode (Solana + EVM Shield)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
pub enum SecuritySeverity {
    Critical,
    High,
    Medium,
    Low,
}

impl SecuritySeverity {
    pub fn label(self) -> &'static str {
        match self {
            Self::Critical => "CRITICAL",
            Self::High => "HIGH",
            Self::Medium => "MEDIUM",
            Self::Low => "LOW",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct SecurityFinding {
    pub path: PathBuf,
    pub line: usize, // 0-based
    pub col: usize,  // 0-based
    pub rule_id: String,
    pub chain: String,
    pub severity: SecuritySeverity,
    pub title: String,
    pub remediation: String,
}

impl SecurityFinding {
    pub fn to_diagnostic(&self) -> Diagnostic {
        let sev = match self.severity {
            SecuritySeverity::Critical | SecuritySeverity::High => Severity::Error,
            SecuritySeverity::Medium => Severity::Warning,
            SecuritySeverity::Low => Severity::Info,
        };
        Diagnostic {
            path: self.path.clone(),
            line: self.line,
            col: self.col,
            severity: sev,
            source: format!("nimodo-web3 ({})", self.chain),
            code: Some(self.rule_id.clone()),
            message: format!("[{}] {}", self.severity.label(), self.title),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct AccountLayoutReport {
    pub name: String,
    pub path: PathBuf,
    pub line: usize, // 0-based
    pub chain: String,
    pub summary: String,
    pub optimization_hint: Option<String>,
}

#[derive(Debug, Clone)]
pub struct InlineWeb3Lens {
    pub line: usize,
    pub text: String,
    pub is_warning: bool,
}

pub struct BlockchainState {
    pub mode: WorkbenchMode,
    pub modal_open: bool,
    pub findings: Vec<SecurityFinding>,
    pub layouts: Vec<AccountLayoutReport>,
    pub selected: usize,
    pub scroll: usize,
}

impl BlockchainState {
    pub fn new(mode: WorkbenchMode) -> Self {
        Self {
            mode,
            modal_open: false,
            findings: Vec::new(),
            layouts: Vec::new(),
            selected: 0,
            scroll: 0,
        }
    }

    pub fn is_web3(&self) -> bool {
        self.mode == WorkbenchMode::Blockchain
    }

    pub fn open_modal(&mut self, workspace_root: &Path) {
        self.modal_open = true;
        self.analyze_workspace(workspace_root);
    }

    pub fn close_modal(&mut self) {
        self.modal_open = false;
    }

    pub fn move_up(&mut self) {
        if self.selected > 0 {
            self.selected -= 1;
        }
    }

    pub fn move_down(&mut self) {
        if self.selected + 1 < self.findings.len() {
            self.selected += 1;
        }
    }

    pub fn selected_finding(&self) -> Option<&SecurityFinding> {
        self.findings.get(self.selected)
    }

    /// Scans all `.rs` (Solana/Anchor) and `.sol` (Solidity) files in the workspace in milliseconds.
    pub fn analyze_workspace(&mut self, workspace_root: &Path) {
        self.findings.clear();
        self.layouts.clear();

        let walker = WalkBuilder::new(workspace_root)
            .hidden(false)
            .git_ignore(true)
            .filter_entry(|e| {
                let n = e.file_name().to_string_lossy();
                n != ".git" && n != "target" && n != "node_modules" && n != "lib" && n != "out"
            })
            .build();

        for entry in walker.flatten() {
            if !entry.file_type().is_some_and(|ft| ft.is_file()) {
                continue;
            }
            let path = entry.into_path();
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_lowercase();
            if ext != "rs" && ext != "sol" {
                continue;
            }
            let Ok(content) = fs::read_to_string(&path) else {
                continue;
            };
            let (f, l) = analyzer::analyze_source(&path, &content);
            self.findings.extend(f);
            self.layouts.extend(l);
        }

        self.findings.sort_by(|a, b| {
            a.severity
                .cmp(&b.severity)
                .then_with(|| a.path.cmp(&b.path))
                .then_with(|| a.line.cmp(&b.line))
        });

        if self.selected >= self.findings.len() {
            self.selected = self.findings.len().saturating_sub(1);
        }
    }

    pub fn lenses_for_file(&self, file_path: &Path) -> Vec<InlineWeb3Lens> {
        if !self.is_web3() {
            return Vec::new();
        }
        let canonical = file_path
            .canonicalize()
            .unwrap_or_else(|_| file_path.to_path_buf());
        self.layouts
            .iter()
            .filter(|l| l.path.canonicalize().unwrap_or_else(|_| l.path.clone()) == canonical)
            .map(|l| InlineWeb3Lens {
                line: l.line,
                text: match &l.optimization_hint {
                    Some(hint) => format!("{} · {}", l.summary, hint),
                    None => l.summary.clone(),
                },
                is_warning: l.optimization_hint.is_some(),
            })
            .collect()
    }

    pub fn severity_counts(&self) -> (usize, usize, usize, usize) {
        let (mut c, mut h, mut m, mut l) = (0, 0, 0, 0);
        for f in &self.findings {
            match f.severity {
                SecuritySeverity::Critical => c += 1,
                SecuritySeverity::High => h += 1,
                SecuritySeverity::Medium => m += 1,
                SecuritySeverity::Low => l += 1,
            }
        }
        (c, h, m, l)
    }

    pub fn security_grade(&self) -> &'static str {
        let (c, h, m, _) = self.severity_counts();
        if c > 0 {
            "D (Critical risks)"
        } else if h > 0 {
            "C (High risks)"
        } else if m > 0 {
            "B (Review warnings)"
        } else {
            "A+ (Clean)"
        }
    }

    pub fn export_markdown(&self, workspace_root: &Path) -> String {
        let (c, h, m, l) = self.severity_counts();
        let mut md = String::new();
        md.push_str("# nimodo Blockchain Pre-Audit Report\n\n");
        md.push_str(&format!(
            "- **Security Grade**: `{}`\n",
            self.security_grade()
        ));
        md.push_str(&format!(
            "- **Findings**: {} Critical · {} High · {} Medium · {} Low\n\n",
            c, h, m, l
        ));

        md.push_str("## Findings\n\n");
        if self.findings.is_empty() {
            md.push_str("_No static security issues detected._\n\n");
        } else {
            for f in &self.findings {
                let rel = f
                    .path
                    .strip_prefix(workspace_root)
                    .unwrap_or(&f.path)
                    .display();
                md.push_str(&format!(
                    "### [{}] `{}` — {}\n- **Location**: `{}:{}` ({})\n- **Remediation**: {}\n\n",
                    f.severity.label(),
                    f.rule_id,
                    f.title,
                    rel,
                    f.line + 1,
                    f.chain,
                    f.remediation
                ));
            }
        }

        if !self.layouts.is_empty() {
            md.push_str("## Account Rent & Storage Layout Analysis\n\n");
            for item in &self.layouts {
                let rel = item
                    .path
                    .strip_prefix(workspace_root)
                    .unwrap_or(&item.path)
                    .display();
                md.push_str(&format!(
                    "- **{}** (`{}:{}` · {}): {}",
                    item.name,
                    rel,
                    item.line + 1,
                    item.chain,
                    item.summary
                ));
                if let Some(hint) = &item.optimization_hint {
                    md.push_str(&format!(" — _{hint}_"));
                }
                md.push('\n');
            }
        }
        md
    }

    pub fn export_json(&self) -> String {
        #[derive(Serialize)]
        struct JsonReport<'a> {
            grade: &'a str,
            findings: &'a [SecurityFinding],
            layouts: &'a [AccountLayoutReport],
        }
        serde_json::to_string_pretty(&JsonReport {
            grade: self.security_grade(),
            findings: &self.findings,
            layouts: &self.layouts,
        })
        .unwrap_or_else(|_| "{}".to_string())
    }
}

pub mod analyzer;
pub mod crypto;
pub mod fixes;
pub mod pda_map;
pub mod test_runner;
pub mod view;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use ignore::WalkBuilder;
use serde::Serialize;

use crate::features::blockchain::crypto::SignatureEntry;
use crate::features::blockchain::pda_map::{InstructionAudit, PdaAccountField};
use crate::features::blockchain::test_runner::{GasMetric, parse_forge_gas_report};
use crate::features::diagnostics::{Diagnostic, Severity};
use crate::shared::path::binary_exists;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockchainTab {
    Findings,
    IxPdaMap,
    SelectorsLayouts,
    Converter,
}

impl BlockchainTab {
    pub fn next(self) -> Self {
        match self {
            Self::Findings => Self::IxPdaMap,
            Self::IxPdaMap => Self::SelectorsLayouts,
            Self::SelectorsLayouts => Self::Converter,
            Self::Converter => Self::Findings,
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
    pub tab: BlockchainTab,
    pub findings: Vec<SecurityFinding>,
    pub layouts: Vec<AccountLayoutReport>,
    pub signatures: Vec<SignatureEntry>,
    pub instructions: Vec<InstructionAudit>,
    pub pdas: Vec<PdaAccountField>,
    pub gas_reports: HashMap<String, GasMetric>,
    pub converter_input: String,
    pub selected: usize,
    pub scroll: usize,
    pub ix_selected: usize,
    pub ix_scroll: usize,
    pub sig_selected: usize,
    pub sig_scroll: usize,
    gas_tx: Sender<HashMap<String, GasMetric>>,
    gas_rx: Receiver<HashMap<String, GasMetric>>,
    gas_dirty: Arc<AtomicBool>,
}

impl BlockchainState {
    pub fn new(mode: WorkbenchMode) -> Self {
        let (gas_tx, gas_rx) = mpsc::channel();
        Self {
            mode,
            modal_open: false,
            tab: BlockchainTab::Findings,
            findings: Vec::new(),
            layouts: Vec::new(),
            signatures: Vec::new(),
            instructions: Vec::new(),
            pdas: Vec::new(),
            gas_reports: HashMap::new(),
            converter_input: String::new(),
            selected: 0,
            scroll: 0,
            ix_selected: 0,
            ix_scroll: 0,
            sig_selected: 0,
            sig_scroll: 0,
            gas_tx,
            gas_rx,
            gas_dirty: Arc::new(AtomicBool::new(false)),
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

    pub fn cycle_tab(&mut self) {
        self.tab = self.tab.next();
    }

    pub fn move_up(&mut self) {
        match self.tab {
            BlockchainTab::Findings => {
                if self.selected > 0 {
                    self.selected -= 1;
                }
            }
            BlockchainTab::IxPdaMap => {
                if self.ix_selected > 0 {
                    self.ix_selected -= 1;
                }
            }
            BlockchainTab::SelectorsLayouts => {
                if self.sig_selected > 0 {
                    self.sig_selected -= 1;
                }
            }
            BlockchainTab::Converter => {}
        }
    }

    pub fn move_down(&mut self) {
        match self.tab {
            BlockchainTab::Findings => {
                if self.selected + 1 < self.findings.len() {
                    self.selected += 1;
                }
            }
            BlockchainTab::IxPdaMap => {
                if self.ix_selected + 1 < self.instructions.len() {
                    self.ix_selected += 1;
                }
            }
            BlockchainTab::SelectorsLayouts => {
                if self.sig_selected + 1 < self.signatures.len() {
                    self.sig_selected += 1;
                }
            }
            BlockchainTab::Converter => {}
        }
    }

    pub fn selected_finding(&self) -> Option<&SecurityFinding> {
        self.findings.get(self.selected)
    }

    pub fn selected_instruction(&self) -> Option<&InstructionAudit> {
        self.instructions.get(self.ix_selected)
    }

    pub fn selected_signature(&self) -> Option<&SignatureEntry> {
        self.signatures.get(self.sig_selected)
    }

    /// Returns the first security finding on `line` of `file_path` (for `Alt+Enter` Quick-Fix).
    pub fn finding_at(&self, file_path: &Path, line: usize) -> Option<&SecurityFinding> {
        let canonical = file_path
            .canonicalize()
            .unwrap_or_else(|_| file_path.to_path_buf());
        self.findings.iter().find(|f| {
            f.line == line && f.path.canonicalize().unwrap_or_else(|_| f.path.clone()) == canonical
        })
    }

    /// Returns a Solidity selector or Anchor discriminator declared on `line` of `file_path`.
    pub fn signature_at(&self, file_path: &Path, line: usize) -> Option<&SignatureEntry> {
        let canonical = file_path
            .canonicalize()
            .unwrap_or_else(|_| file_path.to_path_buf());
        self.signatures.iter().find(|s| {
            s.line == line && s.path.canonicalize().unwrap_or_else(|_| s.path.clone()) == canonical
        })
    }

    /// Polls background `forge test --gas-report` parser results.
    pub fn take_gas_dirty(&mut self) -> bool {
        if !self.gas_dirty.swap(false, Ordering::AcqRel) {
            return false;
        }
        let mut updated = false;
        while let Ok(batch) = self.gas_rx.try_recv() {
            for (k, v) in batch {
                self.gas_reports.insert(k, v);
                updated = true;
            }
        }
        updated
    }

    /// Spawns a non-blocking background `forge test --gas-report` run to refresh inline gas lenses.
    pub fn trigger_forge_gas_refresh(&self, workspace_root: &Path, match_test: Option<String>) {
        if !binary_exists("forge") || !workspace_root.join("foundry.toml").exists() {
            return;
        }
        let root = workspace_root.to_path_buf();
        let tx = self.gas_tx.clone();
        let dirty = Arc::clone(&self.gas_dirty);
        thread::spawn(move || {
            let mut cmd = Command::new("forge");
            cmd.current_dir(&root).args(["test", "--gas-report"]);
            if let Some(filter) = match_test {
                cmd.args(["--match-test", &filter]);
            }
            if let Ok(output) = cmd
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .output()
            {
                let text = String::from_utf8_lossy(&output.stdout);
                let parsed = parse_forge_gas_report(&text);
                if !parsed.is_empty() {
                    let _ = tx.send(parsed);
                    dirty.store(true, Ordering::Release);
                }
            }
        });
    }

    /// Scans all `.rs` (Solana/Anchor) and `.sol` (Solidity) files in the workspace in milliseconds,
    /// running the 28-rule audit DB, 4B/8B selectors, Rent/Storage layouts, and per-IX PDA maps.
    pub fn analyze_workspace(&mut self, workspace_root: &Path) {
        self.findings.clear();
        self.layouts.clear();
        self.signatures.clear();
        self.instructions.clear();
        self.pdas.clear();

        let mut solana_rust_sources: Vec<(PathBuf, Vec<String>)> = Vec::new();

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
            let (f, l, s) = analyzer::analyze_source_full(&path, &content);
            self.findings.extend(f);
            self.layouts.extend(l);
            self.signatures.extend(s);

            if ext == "rs"
                && (content.contains("anchor_lang")
                    || content.contains("#[program]")
                    || content.contains("#[derive(Accounts)]"))
            {
                let stripped = analyzer::strip_comments_and_strings(&content, true);
                solana_rust_sources.push((path, stripped));
            }
        }

        let (instructions, pdas) =
            pda_map::build_ix_and_pda_map(&solana_rust_sources, &self.findings);
        self.instructions = instructions;
        self.pdas = pdas;

        self.findings.sort_by(|a, b| {
            a.severity
                .cmp(&b.severity)
                .then_with(|| a.path.cmp(&b.path))
                .then_with(|| a.line.cmp(&b.line))
        });

        if self.selected >= self.findings.len() {
            self.selected = self.findings.len().saturating_sub(1);
        }
        if self.ix_selected >= self.instructions.len() {
            self.ix_selected = self.instructions.len().saturating_sub(1);
        }
        if self.sig_selected >= self.signatures.len() {
            self.sig_selected = self.signatures.len().saturating_sub(1);
        }
    }

    pub fn lenses_for_file(&self, file_path: &Path) -> Vec<InlineWeb3Lens> {
        if !self.is_web3() {
            return Vec::new();
        }
        let canonical = file_path
            .canonicalize()
            .unwrap_or_else(|_| file_path.to_path_buf());
        let mut by_line: HashMap<usize, (Vec<String>, bool)> = HashMap::new();

        // 1. Anchor Rent & Solidity Storage Slot Packing lenses.
        for l in &self.layouts {
            if l.path.canonicalize().unwrap_or_else(|_| l.path.clone()) == canonical {
                let entry = by_line.entry(l.line).or_insert_with(|| (Vec::new(), false));
                match &l.optimization_hint {
                    Some(hint) => {
                        entry.0.push(format!("{} · {}", l.summary, hint));
                        entry.1 = true;
                    }
                    None => entry.0.push(l.summary.clone()),
                }
            }
        }

        // 2. EVM 4-byte selectors (+ real Foundry gas metric if available) & Anchor 8-byte discriminators.
        for s in &self.signatures {
            if s.path.canonicalize().unwrap_or_else(|_| s.path.clone()) == canonical {
                let entry = by_line.entry(s.line).or_insert_with(|| (Vec::new(), false));
                let mut label = format!("🔑 {}", s.hex_id);
                if let Some(clash) = &s.collision_with {
                    label.push_str(&format!(" ⚠ CLASH w/ {clash}"));
                    entry.1 = true;
                }
                if s.chain == "Solidity/EVM"
                    && s.kind == "function"
                    && let Some(gas) = self.gas_reports.get(&s.name)
                {
                    label.push_str(&format!(
                        " · ⛽ avg {} gas (max {})",
                        gas.avg_gas, gas.max_gas
                    ));
                }
                entry.0.push(label);
            }
        }

        // 3. Per-instruction Anchor audit verdict badge.
        for ix in &self.instructions {
            if ix.path.canonicalize().unwrap_or_else(|_| ix.path.clone()) == canonical {
                let entry = by_line
                    .entry(ix.line)
                    .or_insert_with(|| (Vec::new(), false));
                if ix.finding_ids.is_empty() {
                    entry.0.push(format!(
                        "✓ IX PASS ({} PDA · {} Signer)",
                        ix.pda_count, ix.signer_count
                    ));
                } else {
                    entry.0.push(format!(
                        "⚠ IX {} [{}]",
                        ix.status,
                        ix.finding_ids.join(", ")
                    ));
                    entry.1 = true;
                }
            }
        }

        let mut lenses: Vec<InlineWeb3Lens> = by_line
            .into_iter()
            .map(|(line, (parts, is_warning))| InlineWeb3Lens {
                line,
                text: parts.join("  ·  "),
                is_warning,
            })
            .collect();
        lenses.sort_by_key(|l| l.line);
        lenses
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
            "- **Findings**: {} Critical · {} High · {} Medium · {} Low\n",
            c, h, m, l
        ));
        md.push_str(&format!(
            "- **Audited**: {} Anchor Instructions · {} PDAs/Accounts · {} Selectors/Discriminators\n\n",
            self.instructions.len(),
            self.pdas.len(),
            self.signatures.len()
        ));

        if !self.instructions.is_empty() {
            md.push_str("## Per-Instruction (IX) Audit Matrix\n\n");
            md.push_str("| Instruction | Discriminator | Accounts Struct | PDAs | Signers | Findings | Status |\n");
            md.push_str("|---|---|---|---|---|---|---|\n");
            for ix in &self.instructions {
                let acc = ix.accounts_struct.as_deref().unwrap_or("-");
                let f_str = if ix.finding_ids.is_empty() {
                    "None".to_string()
                } else {
                    ix.finding_ids.join(", ")
                };
                md.push_str(&format!(
                    "| `{}` | `{}` | `{}` | {} | {} | {} | **{}** |\n",
                    ix.name,
                    ix.discriminator_hex,
                    acc,
                    ix.pda_count,
                    ix.signer_count,
                    f_str,
                    ix.status
                ));
            }
            md.push('\n');
        }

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
            instructions: &'a [InstructionAudit],
            pdas: &'a [PdaAccountField],
            signatures: &'a [SignatureEntry],
            layouts: &'a [AccountLayoutReport],
        }
        serde_json::to_string_pretty(&JsonReport {
            grade: self.security_grade(),
            findings: &self.findings,
            instructions: &self.instructions,
            pdas: &self.pdas,
            signatures: &self.signatures,
            layouts: &self.layouts,
        })
        .unwrap_or_else(|_| "{}".to_string())
    }
}

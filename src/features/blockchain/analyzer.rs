use std::path::Path;

use crate::features::blockchain::{AccountLayoutReport, SecurityFinding, SecuritySeverity};

/// Solana standard rent calculation: `(data_bytes + 128) * 6_960` lamports (~2 years exempt).
const SOLANA_ACCOUNT_OVERHEAD_BYTES: usize = 128;
const LAMPORTS_PER_BYTE_2Y: u64 = 6_960;
const LAMPORTS_PER_SOL: f64 = 1_000_000_000.0;

/// Runs fast, zero-dependency static security & layout analysis on Solana/Anchor (`.rs`) and Solidity (`.sol`) files.
pub fn analyze_source(
    path: &Path,
    content: &str,
) -> (Vec<SecurityFinding>, Vec<AccountLayoutReport>) {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    match ext.as_str() {
        "sol" => analyze_solidity(path, content),
        "rs" => analyze_solana_rust(path, content),
        _ => (Vec::new(), Vec::new()),
    }
}

/// Strips line comments (`//`), multi-line block comments (`/* ... */`, including nested Rust blocks),
/// and string literals (`"..."`) while preserving exact 1:1 line indices so static rules never trigger
/// false positives on comments or string messages.
fn strip_comments_and_strings(content: &str, nested_block_comments: bool) -> Vec<String> {
    let bytes = content.as_bytes();
    let mut out = String::with_capacity(content.len());
    let mut i = 0usize;
    let mut block_depth = 0usize;
    let mut in_line_comment = false;
    let mut in_double_str = false;
    let mut escape = false;

    while i < bytes.len() {
        let b = bytes[i];
        if b == b'\n' {
            in_line_comment = false;
            escape = false;
            out.push('\n');
            i += 1;
            continue;
        }
        if in_line_comment {
            out.push(' ');
            i += 1;
            continue;
        }
        if block_depth > 0 {
            if nested_block_comments && b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
                block_depth += 1;
                out.push_str("  ");
                i += 2;
                continue;
            }
            if b == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                block_depth -= 1;
                out.push_str("  ");
                i += 2;
                continue;
            }
            out.push(' ');
            i += 1;
            continue;
        }
        if in_double_str {
            if escape {
                escape = false;
            } else if b == b'\\' {
                escape = true;
            } else if b == b'"' {
                in_double_str = false;
                out.push('"');
                i += 1;
                continue;
            }
            out.push(' ');
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            in_line_comment = true;
            out.push_str("  ");
            i += 2;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            block_depth = 1;
            out.push_str("  ");
            i += 2;
            continue;
        }
        if b == b'"' {
            in_double_str = true;
            out.push('"');
            i += 1;
            continue;
        }
        // Preserve multi-byte UTF-8 safely.
        if let Some(ch) = content[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            i += 1;
        }
    }

    out.lines().map(ToString::to_string).collect()
}

// ============================================================================
// Solana / Anchor Static Security & Account Rent Analyzer
// ============================================================================
fn analyze_solana_rust(
    path: &Path,
    content: &str,
) -> (Vec<SecurityFinding>, Vec<AccountLayoutReport>) {
    let is_solana_file = content.contains("anchor_lang")
        || content.contains("solana_program")
        || content.contains("pinocchio")
        || content.contains("#[program]")
        || content.contains("#[account]")
        || content.contains("#[derive(Accounts)]");

    if !is_solana_file {
        return (Vec::new(), Vec::new());
    }

    let mut findings = Vec::new();
    let mut layouts = Vec::new();
    let raw_lines: Vec<&str> = content.lines().collect();
    let code_lines = strip_comments_and_strings(content, true);

    let mut pending_cfg_test = false;
    let mut test_brace_depth = 0i32;
    let mut in_accounts_struct = false;
    let mut accounts_brace_depth = 0i32;

    for (idx, code_line) in code_lines.iter().enumerate() {
        let trimmed = code_line.trim();
        let raw_line = raw_lines.get(idx).copied().unwrap_or("");
        if trimmed.is_empty() {
            continue;
        }

        // Scope-aware `#[cfg(test)] mod tests { ... }` skipping so code AFTER test blocks is still audited!
        if trimmed.contains("#[cfg(test)]") {
            pending_cfg_test = true;
            continue;
        }
        let open_braces = trimmed.matches('{').count() as i32;
        let close_braces = trimmed.matches('}').count() as i32;
        if pending_cfg_test {
            if open_braces > 0 {
                test_brace_depth = open_braces - close_braces;
                pending_cfg_test = false;
            }
            continue;
        }
        if test_brace_depth > 0 {
            test_brace_depth += open_braces - close_braces;
            continue;
        }

        // Track `#[derive(Accounts)]` blocks.
        if trimmed.contains("derive(") && trimmed.contains("Accounts") {
            in_accounts_struct = true;
            accounts_brace_depth = 0;
        }
        if in_accounts_struct {
            accounts_brace_depth += open_braces - close_braces;
        }

        // SOL-001: AccountInfo / UncheckedAccount without `/// CHECK:` comment above.
        if (trimmed.contains("AccountInfo<") || trimmed.contains("UncheckedAccount<"))
            && !trimmed.starts_with("use ")
            && !has_nearby_check_comment(&raw_lines, idx)
        {
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: raw_line.find("Account").unwrap_or(0),
                rule_id: "SOL-001".to_string(),
                chain: "Solana/Anchor".to_string(),
                severity: SecuritySeverity::Critical,
                title: "Unchecked AccountInfo/UncheckedAccount without `/// CHECK:` safety doc"
                    .to_string(),
                remediation:
                    "Prefer typed `Account<'info, T>`, `Signer<'info>`, or document owner/key validation with `/// CHECK: ...`."
                        .to_string(),
            });
        }

        // SOL-002: Authority/Admin/Owner field inside `#[derive(Accounts)]` not typed as `Signer`.
        if in_accounts_struct
            && trimmed.contains(':')
            && !trimmed.contains("Signer<")
            && !trimmed.starts_with('#')
            && let Some((field_part, ty_part)) = trimmed.split_once(':')
        {
            let fname = field_part
                .trim()
                .trim_start_matches("pub ")
                .trim()
                .to_lowercase();
            let is_priv = matches!(
                fname.as_str(),
                "authority" | "admin" | "owner" | "payer" | "signer"
            );
            if is_priv && !ty_part.contains("Signer") && !ty_part.contains("Pubkey") {
                findings.push(SecurityFinding {
                    path: path.to_path_buf(),
                    line: idx,
                    col: 0,
                    rule_id: "SOL-002".to_string(),
                    chain: "Solana/Anchor".to_string(),
                    severity: SecuritySeverity::High,
                    title: format!("Privileged account `{fname}` is not typed as `Signer<'info>`"),
                    remediation: "Change field type to `Signer<'info>` or enforce explicit signature verification.".to_string(),
                });
            }
        }

        // SOL-003: `.unwrap()` or `.expect(` inside on-chain program code.
        if let Some(pos) = trimmed
            .find(".unwrap()")
            .or_else(|| trimmed.find(".expect("))
        {
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: pos,
                rule_id: "SOL-003".to_string(),
                chain: "Solana/Anchor".to_string(),
                severity: SecuritySeverity::High,
                title: "`.unwrap()` / `.expect()` on-chain can panic and halt instruction"
                    .to_string(),
                remediation:
                    "Return a custom Anchor `ErrorCode` using `?` or `.ok_or(ErrorCode::...)`."
                        .to_string(),
            });
        }

        // SOL-004: `init_if_needed` re-initialization warning.
        if trimmed.contains("init_if_needed") {
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: raw_line.find("init_if_needed").unwrap_or(0),
                rule_id: "SOL-004".to_string(),
                chain: "Solana/Anchor".to_string(),
                severity: SecuritySeverity::High,
                title: "`init_if_needed` risks re-initialization attacks if state isn't guarded"
                    .to_string(),
                remediation: "Verify `account.is_initialized` guard or split into separate `init` and `update` instructions."
                    .to_string(),
            });
        }

        // SOL-005: Unchecked arithmetic (`+=`, `-=`, `*=`, `/=`) on lamports/balances/amounts.
        if (trimmed.contains(" + ")
            || trimmed.contains(" - ")
            || trimmed.contains(" * ")
            || trimmed.contains(" += ")
            || trimmed.contains(" -= ")
            || trimmed.contains(" *= "))
            && !trimmed.contains("checked_")
            && !trimmed.contains("saturating_")
            && (trimmed.contains("amount")
                || trimmed.contains("balance")
                || trimmed.contains("lamport")
                || trimmed.contains("supply")
                || trimmed.contains("price")
                || trimmed.contains("fee")
                || trimmed.contains("shares"))
        {
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: 0,
                rule_id: "SOL-005".to_string(),
                chain: "Solana/Anchor".to_string(),
                severity: SecuritySeverity::High,
                title: "Potential unchecked arithmetic on financial variable".to_string(),
                remediation:
                    "Use `.checked_add()` / `.checked_sub()` / `.checked_mul()` and map `None` to `ErrorCode::MathOverflow`."
                        .to_string(),
            });
        }

        // SOL-006: Raw `invoke(` or `invoke_signed(` CPI.
        if (trimmed.contains("invoke(") || trimmed.contains("invoke_signed("))
            && !trimmed.starts_with("use ")
        {
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: 0,
                rule_id: "SOL-006".to_string(),
                chain: "Solana/Anchor".to_string(),
                severity: SecuritySeverity::Medium,
                title: "Raw CPI (`invoke`/`invoke_signed`) — verify target program ID explicitly"
                    .to_string(),
                remediation:
                    "Prefer Anchor `CpiContext` with typed `Program<'info, Target>` to prevent arbitrary CPI spoofing."
                        .to_string(),
            });
        }

        // SOL-007: PDA `seeds = [...]` without `bump` constraint nearby.
        if trimmed.contains("seeds =") && !has_nearby_token_owned(&code_lines, idx, "bump", 5) {
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: raw_line.find("seeds").unwrap_or(0),
                rule_id: "SOL-007".to_string(),
                chain: "Solana/Anchor".to_string(),
                severity: SecuritySeverity::Medium,
                title: "PDA `seeds = [...]` without canonical `bump` verification".to_string(),
                remediation: "Add `bump` or `bump = account.bump` inside `#[account(...)]` to enforce the canonical PDA."
                    .to_string(),
            });
        }

        // Inline Anchor `#[account]` byte size + Rent exempt calculator!
        if (trimmed == "#[account]" || trimmed.starts_with("#[account("))
            && let Some(layout) = parse_anchor_account_struct(path, &code_lines, idx)
        {
            layouts.push(layout);
        }

        if in_accounts_struct && accounts_brace_depth <= 0 && close_braces > 0 {
            in_accounts_struct = false;
        }
    }

    (findings, layouts)
}

fn parse_anchor_account_struct(
    path: &Path,
    lines: &[String],
    attr_line: usize,
) -> Option<AccountLayoutReport> {
    // Look ahead up to 5 lines for `pub struct Name {`.
    let mut struct_line = None;
    let mut struct_name = String::new();
    for (offset, line) in lines.iter().enumerate().skip(attr_line + 1).take(5) {
        let t = line.trim();
        if let Some(rest) = t
            .strip_prefix("pub struct ")
            .or_else(|| t.strip_prefix("struct "))
        {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() {
                struct_name = name;
                struct_line = Some(offset);
                break;
            }
        }
    }
    let start = struct_line?;

    let mut data_bytes = 8usize; // Anchor 8-byte discriminator
    let mut has_dynamic = false;
    for line in lines.iter().skip(start + 1) {
        let t = line.trim();
        if t.starts_with('}') {
            break;
        }
        if t.is_empty() || t.starts_with('#') || !t.contains(':') {
            continue;
        }
        if let Some((_, ty_raw)) = t.split_once(':') {
            let ty = ty_raw.trim().trim_end_matches(',').trim();
            let (sz, dyn_flag) = estimate_borsh_size(ty);
            data_bytes += sz;
            if dyn_flag {
                has_dynamic = true;
            }
        }
    }

    let rent_lamports = (data_bytes + SOLANA_ACCOUNT_OVERHEAD_BYTES) as u64 * LAMPORTS_PER_BYTE_2Y;
    let rent_sol = rent_lamports as f64 / LAMPORTS_PER_SOL;
    let prefix = if has_dynamic { "≥" } else { "" };
    let summary = format!(
        "📦 {prefix}{data_bytes} B (8 disc + {}) · Rent ~{rent_sol:.5} SOL",
        data_bytes.saturating_sub(8)
    );
    let hint = has_dynamic
        .then(|| "Contains Vec/String — define #[max_len(...)] for InitSpace".to_string());

    Some(AccountLayoutReport {
        name: struct_name,
        path: path.to_path_buf(),
        line: start,
        chain: "Solana/Anchor".to_string(),
        summary,
        optimization_hint: hint,
    })
}

fn estimate_borsh_size(ty: &str) -> (usize, bool) {
    let clean = ty.replace(' ', "");
    match clean.as_str() {
        "bool" | "u8" | "i8" => (1, false),
        "u16" | "i16" => (2, false),
        "u32" | "i32" | "f32" => (4, false),
        "u64" | "i64" | "f64" => (8, false),
        "u128" | "i128" => (16, false),
        "Pubkey" | "solana_program::pubkey::Pubkey" => (32, false),
        "String" => (4, true),
        s if s.starts_with("Option<") && s.ends_with('>') => {
            let inner = &s[7..s.len() - 1];
            let (sz, d) = estimate_borsh_size(inner);
            (1 + sz, d)
        }
        s if s.starts_with("Vec<") && s.ends_with('>') => (4, true),
        s if s.starts_with('[') && s.ends_with(']') => {
            if let Some((elem, count_s)) = s[1..s.len() - 1].split_once(';')
                && let Ok(n) = count_s.parse::<usize>()
            {
                let (esz, d) = estimate_borsh_size(elem);
                return (esz * n, d);
            }
            (0, true)
        }
        _ => (32, true),
    }
}

// ============================================================================
// Solidity / EVM Static Security & Storage Slot Packing Analyzer
// ============================================================================
fn analyze_solidity(
    path: &Path,
    content: &str,
) -> (Vec<SecurityFinding>, Vec<AccountLayoutReport>) {
    let mut findings = Vec::new();
    let mut layouts = Vec::new();
    let raw_lines: Vec<&str> = content.lines().collect();
    let code_lines = strip_comments_and_strings(content, false);

    for (idx, code_line) in code_lines.iter().enumerate() {
        let trimmed = code_line.trim();
        let raw_line = raw_lines.get(idx).copied().unwrap_or("");
        if trimmed.is_empty() {
            continue;
        }

        // EVM-001: tx.origin authorization phishing.
        if trimmed.contains("tx.origin") {
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: raw_line.find("tx.origin").unwrap_or(0),
                rule_id: "EVM-001".to_string(),
                chain: "Solidity/EVM".to_string(),
                severity: SecuritySeverity::Critical,
                title: "Use of `tx.origin` exposes contract to phishing attacks".to_string(),
                remediation: "Replace `tx.origin` with `msg.sender` for authorization checks."
                    .to_string(),
            });
        }

        // EVM-002: delegatecall risk.
        if trimmed.contains("delegatecall(") {
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: raw_line.find("delegatecall").unwrap_or(0),
                rule_id: "EVM-002".to_string(),
                chain: "Solidity/EVM".to_string(),
                severity: SecuritySeverity::Critical,
                title: "`delegatecall` executes external code in caller's storage context"
                    .to_string(),
                remediation:
                    "Ensure target address is immutable/whitelisted and storage layouts match."
                        .to_string(),
            });
        }

        // EVM-003: selfdestruct deprecated / critical.
        if trimmed.contains("selfdestruct(") {
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: raw_line.find("selfdestruct").unwrap_or(0),
                rule_id: "EVM-003".to_string(),
                chain: "Solidity/EVM".to_string(),
                severity: SecuritySeverity::Critical,
                title: "`selfdestruct` is deprecated (EIP-6780) and dangerous".to_string(),
                remediation: "Remove `selfdestruct` and use pausable/withdrawal patterns."
                    .to_string(),
            });
        }

        // EVM-004: low-level `.call{value:` reentrancy / unchecked return.
        if trimmed.contains(".call{") || trimmed.contains(".call(") {
            let checks_bool = trimmed.contains("(bool") || trimmed.contains("require(");
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: raw_line.find(".call").unwrap_or(0),
                rule_id: "EVM-004".to_string(),
                chain: "Solidity/EVM".to_string(),
                severity: if checks_bool {
                    SecuritySeverity::Medium
                } else {
                    SecuritySeverity::High
                },
                title: if checks_bool {
                    "External `.call` — verify CEI pattern & `nonReentrant` guard".to_string()
                } else {
                    "Unchecked low-level `.call` return value (reentrancy & silent fail risk)"
                        .to_string()
                },
                remediation:
                    "Capture `(bool ok, ) = target.call{...}(...)`, require `ok`, update state first (CEI), and add `nonReentrant`."
                        .to_string(),
            });
        }

        // EVM-005: Floating pragma (`^`).
        if trimmed.starts_with("pragma solidity") && trimmed.contains('^') {
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: raw_line.find('^').unwrap_or(0),
                rule_id: "EVM-005".to_string(),
                chain: "Solidity/EVM".to_string(),
                severity: SecuritySeverity::Low,
                title: "Floating Solidity pragma (`^`) — pin version before mainnet deploy"
                    .to_string(),
                remediation: "Lock compiler version (e.g. `pragma solidity 0.8.28;`) for deterministic builds."
                    .to_string(),
            });
        }

        // EVM-006: `.transfer(` / `.send(` fixed 2300 gas stipend.
        if trimmed.contains(".transfer(") || trimmed.contains(".send(") {
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: 0,
                rule_id: "EVM-006".to_string(),
                chain: "Solidity/EVM".to_string(),
                severity: SecuritySeverity::Medium,
                title: "`.transfer()`/`.send()` uses fixed 2300 gas stipend (breaks smart wallets)"
                    .to_string(),
                remediation:
                    "Use `(bool ok, ) = to.call{value: amount}(\"\"); require(ok);` with CEI."
                        .to_string(),
            });
        }

        // EVM-007: `unchecked {` arithmetic review.
        if trimmed.starts_with("unchecked") && trimmed.contains('{') {
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: 0,
                rule_id: "EVM-007".to_string(),
                chain: "Solidity/EVM".to_string(),
                severity: SecuritySeverity::Low,
                title: "`unchecked` block bypasses Solidity 0.8+ overflow protection".to_string(),
                remediation: "Verify mathematical bounds explicitly before entering `unchecked`."
                    .to_string(),
            });
        }

        // Inline Solidity Contract Storage Slot Packing Lens!
        if (trimmed.starts_with("contract ") || trimmed.starts_with("abstract contract "))
            && trimmed.contains('{')
            && let Some(layout) = analyze_solidity_contract_storage(path, &code_lines, idx)
        {
            layouts.push(layout);
        }
    }

    (findings, layouts)
}

fn analyze_solidity_contract_storage(
    path: &Path,
    lines: &[String],
    contract_line: usize,
) -> Option<AccountLayoutReport> {
    let header = lines[contract_line].trim();
    let after_kw = header
        .strip_prefix("abstract contract ")
        .or_else(|| header.strip_prefix("contract "))?;
    let name: String = after_kw
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    if name.is_empty() {
        return None;
    }

    let mut depth = 0i32;
    let mut var_sizes: Vec<usize> = Vec::new();
    for line in lines.iter().skip(contract_line) {
        let t = line.trim();
        let prev_depth = depth;
        depth += t.matches('{').count() as i32;
        depth -= t.matches('}').count() as i32;
        if depth <= 0 && !t.starts_with("contract ") && !t.starts_with("abstract contract ") {
            break;
        }
        // Only inspect top-level contract state declarations (ignore nested structs/enums/functions).
        if prev_depth != 1 || depth != 1 {
            continue;
        }
        if t.is_empty()
            || t.starts_with("function ")
            || t.starts_with("event ")
            || t.starts_with("error ")
            || t.starts_with("modifier ")
            || t.starts_with("constructor")
            || t.starts_with("struct ")
            || t.starts_with("enum ")
            || t.starts_with("using ")
            || t.starts_with("type ")
            || t.contains(" constant ")
            || t.contains(" immutable ")
            || !t.ends_with(';')
        {
            continue;
        }
        if let Some(first_tok) = t.split_whitespace().next()
            && let Some(sz) = solidity_slot_bytes(first_tok)
        {
            var_sizes.push(sz);
        }
    }

    if var_sizes.is_empty() {
        return None;
    }

    let actual_slots = pack_slots(&var_sizes);
    let mut optimal_order = var_sizes.clone();
    optimal_order.sort_by(|a, b| b.cmp(a));
    let optimal_slots = pack_slots(&optimal_order);

    let summary = format!(
        "⛽ Storage: {} slot(s) ({} state var{})",
        actual_slots,
        var_sizes.len(),
        if var_sizes.len() == 1 { "" } else { "s" }
    );
    let hint = if optimal_slots < actual_slots {
        Some(format!(
            "Reorder state vars to save {} slot(s) (~{}k gas)",
            actual_slots - optimal_slots,
            (actual_slots - optimal_slots) * 20
        ))
    } else {
        None
    };

    Some(AccountLayoutReport {
        name,
        path: path.to_path_buf(),
        line: contract_line,
        chain: "Solidity/EVM".to_string(),
        summary,
        optimization_hint: hint,
    })
}

fn solidity_slot_bytes(ty: &str) -> Option<usize> {
    match ty {
        "bool" | "uint8" | "int8" | "bytes1" => Some(1),
        "uint16" | "int16" | "bytes2" => Some(2),
        "uint32" | "int32" | "bytes4" => Some(4),
        "uint64" | "int64" | "bytes8" => Some(8),
        "uint96" | "int96" => Some(12),
        "uint128" | "int128" | "bytes16" => Some(16),
        "address" | "bytes20" => Some(20),
        "uint" | "int" | "uint256" | "int256" | "bytes32" | "string" | "bytes" => Some(32),
        s if s.starts_with("mapping(") => Some(32),
        _ => None,
    }
}

fn pack_slots(sizes: &[usize]) -> usize {
    let mut slots = 0usize;
    let mut used = 32usize;
    for &sz in sizes {
        if used + sz > 32 {
            slots += 1;
            used = sz;
        } else {
            used += sz;
        }
    }
    slots
}

fn has_nearby_check_comment(lines: &[&str], idx: usize) -> bool {
    let start = idx.saturating_sub(4);
    lines[start..idx]
        .iter()
        .any(|l| l.contains("CHECK:") || l.contains("check:"))
}

fn has_nearby_token_owned(lines: &[String], idx: usize, token: &str, radius: usize) -> bool {
    let start = idx.saturating_sub(radius);
    let end = (idx + radius + 1).min(lines.len());
    lines[start..end].iter().any(|l| l.contains(token))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn detects_anchor_security_issues_and_calculates_rent() {
        let code = r#"
use anchor_lang::prelude::*;

#[account]
pub struct Vault {
    pub authority: Pubkey,
    pub balance: u64,
    pub bump: u8,
}

#[derive(Accounts)]
pub struct Withdraw<'info> {
    pub authority: AccountInfo<'info>,
}

pub fn withdraw(ctx: Context<Withdraw>, amount: u64) -> Result<()> {
    let new_balance = ctx.accounts.vault.balance - amount;
    let x = Some(1u64).unwrap();
    Ok(())
}
"#;
        let (findings, layouts) = analyze_source(&PathBuf::from("src/lib.rs"), code);
        assert!(findings.iter().any(|f| f.rule_id == "SOL-001"));
        assert!(findings.iter().any(|f| f.rule_id == "SOL-002"));
        assert!(findings.iter().any(|f| f.rule_id == "SOL-003"));
        assert!(findings.iter().any(|f| f.rule_id == "SOL-005"));
        assert_eq!(layouts.len(), 1);
        // 8 disc + 32 Pubkey + 8 u64 + 1 u8 = 49 bytes
        assert!(layouts[0].summary.contains("49 B"));
    }

    #[test]
    fn detects_solidity_security_and_storage_packing() {
        let code = r#"
pragma solidity ^0.8.20;
contract Treasury {
    bool public paused;
    uint256 public total;
    address public owner;

    function rug(address to) external {
        require(tx.origin == owner);
        to.call{value: 1 ether}("");
    }
}
"#;
        let (findings, layouts) = analyze_source(&PathBuf::from("src/Treasury.sol"), code);
        assert!(findings.iter().any(|f| f.rule_id == "EVM-001"));
        assert!(findings.iter().any(|f| f.rule_id == "EVM-004"));
        assert!(findings.iter().any(|f| f.rule_id == "EVM-005"));
        assert_eq!(layouts.len(), 1);
        // bool(1), uint256(32), address(20) -> 3 slots, packable to 2 slots!
        assert!(layouts[0].summary.contains("3 slot(s)"));
        assert!(layouts[0].optimization_hint.is_some());
    }

    #[test]
    fn ignores_comments_strings_and_nested_structs_in_web3_analyzer() {
        let sol = r#"
pragma solidity 0.8.28;
/*
 * Warning docs: never use tx.origin or selfdestruct(addr) or delegatecall(data)
 */
contract SafeVault {
    struct Meta {
        bool flag;
        uint256 big;
        address who;
    }
    uint256 public total;
    string public note = "avoid tx.origin and .call(";
}
"#;
        let (findings, layouts) = analyze_source(&PathBuf::from("src/SafeVault.sol"), sol);
        assert!(
            findings.is_empty(),
            "comments and strings must not trigger false positives: {findings:?}"
        );
        // Only `total` (32B) and `note` (32B) are top-level state vars (struct Meta fields ignored).
        assert_eq!(layouts.len(), 1);
        assert!(layouts[0].summary.contains("2 slot(s)"));
        assert!(layouts[0].optimization_hint.is_none());

        // Rust: `#[cfg(test)] mod tests { ... }` skipped, but code AFTER it is still audited!
        let rs = r#"
use anchor_lang::prelude::*;
#[cfg(test)]
mod tests {
    fn ok_in_test() { let _ = Some(1).unwrap(); }
}
pub fn prod_handler() {
    /* .unwrap() inside block comment ignored */
    let _msg = ".unwrap() inside string ignored";
    let _boom = Some(42).unwrap();
}
"#;
        let (rs_findings, _) = analyze_source(&PathBuf::from("programs/lib.rs"), rs);
        assert_eq!(rs_findings.len(), 1);
        assert_eq!(rs_findings[0].rule_id, "SOL-003");
        assert_eq!(rs_findings[0].line, 9);
    }
}

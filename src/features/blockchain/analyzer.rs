use std::path::Path;

use crate::features::blockchain::crypto::{SignatureEntry, extract_signatures_and_collisions};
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
    let (findings, layouts, _) = analyze_source_full(path, content);
    (findings, layouts)
}

/// Full Web3 analysis returning security findings (28 rules backed by the `solana-security-audit` DB),
/// Anchor Rent / Solidity Storage layouts, and EVM 4-byte selectors / Anchor 8-byte discriminators.
pub fn analyze_source_full(
    path: &Path,
    content: &str,
) -> (
    Vec<SecurityFinding>,
    Vec<AccountLayoutReport>,
    Vec<SignatureEntry>,
) {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    match ext.as_str() {
        "sol" => analyze_solidity(path, content),
        "rs" => analyze_solana_rust(path, content),
        _ => (Vec::new(), Vec::new(), Vec::new()),
    }
}

/// Strips line comments (`//`), multi-line block comments (`/* ... */`, including nested Rust blocks),
/// and string literals (`"..."`) while preserving exact 1:1 line indices so static rules never trigger
/// false positives on comments or string messages.
pub(crate) fn strip_comments_and_strings(
    content: &str,
    nested_block_comments: bool,
) -> Vec<String> {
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
// Solana / Anchor Static Security (Backed by `solana-security-audit` CASO-001..033)
// ============================================================================
fn analyze_solana_rust(
    path: &Path,
    content: &str,
) -> (
    Vec<SecurityFinding>,
    Vec<AccountLayoutReport>,
    Vec<SignatureEntry>,
) {
    let is_solana_file = content.contains("anchor_lang")
        || content.contains("solana_program")
        || content.contains("pinocchio")
        || content.contains("#[program]")
        || content.contains("#[account]")
        || content.contains("#[derive(Accounts)]");

    if !is_solana_file {
        return (Vec::new(), Vec::new(), Vec::new());
    }

    let mut findings = Vec::new();
    let mut layouts = Vec::new();
    let raw_lines: Vec<&str> = content.lines().collect();
    let code_lines = strip_comments_and_strings(content, true);
    let (signatures, _) = extract_signatures_and_collisions(path, &code_lines);

    let path_str = path.to_string_lossy();
    let is_program_src = path_str.contains("programs/") && path_str.contains("/src/");
    let mut pending_cfg_test = false;
    let mut test_brace_depth = 0i32;
    let mut in_accounts_struct = false;
    let mut accounts_brace_depth = 0i32;
    let mut error_code_count = 0usize;

    for (idx, code_line) in code_lines.iter().enumerate() {
        let trimmed = code_line.trim();
        let raw_line = raw_lines.get(idx).copied().unwrap_or("");
        if trimmed.is_empty() {
            continue;
        }

        // Scope-aware `#[cfg(test)] mod tests { ... }` skipping (plus SOL-017 checklist H alert in `programs/`).
        if trimmed.contains("#[cfg(test)]") {
            if is_program_src {
                findings.push(SecurityFinding {
                    path: path.to_path_buf(),
                    line: idx,
                    col: 0,
                    rule_id: "SOL-017".to_string(),
                    chain: "Solana/Anchor".to_string(),
                    severity: SecuritySeverity::Low,
                    title: "Inline `#[cfg(test)]` inside `programs/` source (Audit Checklist H)"
                        .to_string(),
                    remediation:
                        "Keep on-chain program sources clean and place integration tests under external `tests/`."
                            .to_string(),
                });
            }
            if !trimmed.ends_with(';') {
                pending_cfg_test = true;
            }
            continue;
        }
        let open_braces = trimmed.matches('{').count() as i32;
        let close_braces = trimmed.matches('}').count() as i32;
        if pending_cfg_test {
            if open_braces > 0 {
                test_brace_depth = open_braces - close_braces;
                pending_cfg_test = false;
            } else if trimmed.ends_with(';') {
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

        // SOL-001 (CASO-001): AccountInfo / UncheckedAccount without `/// CHECK:` comment above.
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
                title: "Unchecked AccountInfo/UncheckedAccount without `/// CHECK:` [CASO-001]"
                    .to_string(),
                remediation:
                    "Prefer typed `Account<'info, T>`, `Signer<'info>`, or document owner/key validation with `/// CHECK: ...`."
                        .to_string(),
            });
        }

        // SOL-002 (CASO-001): Authority/Admin/Owner field inside `#[derive(Accounts)]` not typed as `Signer`.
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
                    title: format!(
                        "Privileged account `{fname}` is not typed as `Signer<'info>` [CASO-001]"
                    ),
                    remediation:
                        "Change field type to `Signer<'info>` or enforce explicit signature verification."
                            .to_string(),
                });
            }

            // SOL-008 (CASO-004/011): TokenAccount without `token::mint` or `address =` constraint above.
            if (ty_part.contains("TokenAccount>") || ty_part.contains("TokenAccount,"))
                && !has_prior_tokens(
                    &code_lines,
                    idx,
                    &["token::mint", "address =", "associated_token::mint"],
                    6,
                )
            {
                findings.push(SecurityFinding {
                    path: path.to_path_buf(),
                    line: idx,
                    col: 0,
                    rule_id: "SOL-008".to_string(),
                    chain: "Solana/Anchor".to_string(),
                    severity: SecuritySeverity::Critical,
                    title: format!(
                        "TokenAccount `{fname}` missing `token::mint` / `address` binding [CASO-004]"
                    ),
                    remediation:
                        "Bind `token::mint = expected_mint` or `address = state.vault` to prevent fake-mint / vault spoofing."
                            .to_string(),
                });
            }

            // SOL-013 (CASO-030): User TokenAccount missing `token::authority =` (delegate burn/debit risk).
            let is_user_ata = fname.contains("user")
                || fname.contains("investor")
                || fname.contains("staker")
                || fname.contains("from")
                || fname.contains("payer");
            if is_user_ata
                && (ty_part.contains("TokenAccount>") || ty_part.contains("TokenAccount,"))
                && !has_prior_tokens(
                    &code_lines,
                    idx,
                    &["token::authority", "associated_token::authority"],
                    6,
                )
            {
                findings.push(SecurityFinding {
                    path: path.to_path_buf(),
                    line: idx,
                    col: 0,
                    rule_id: "SOL-013".to_string(),
                    chain: "Solana/Anchor".to_string(),
                    severity: SecuritySeverity::High,
                    title: format!(
                        "User TokenAccount `{fname}` missing `token::authority` check [CASO-030]"
                    ),
                    remediation:
                        "Add `token::authority = signer` so an SPL delegate cannot burn or debit another user's tokens."
                            .to_string(),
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

        // SOL-004 (CASO-012): `init_if_needed` re-initialization / silent vault reuse warning.
        if trimmed.contains("init_if_needed") {
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: raw_line.find("init_if_needed").unwrap_or(0),
                rule_id: "SOL-004".to_string(),
                chain: "Solana/Anchor".to_string(),
                severity: SecuritySeverity::High,
                title: "`init_if_needed` risks re-initialization / silent vault reuse [CASO-012]"
                    .to_string(),
                remediation:
                    "Prefer strict `init` or guard with `account.is_initialized` and split init/update instructions."
                        .to_string(),
            });
        }

        // SOL-005 (CASO-033): Unchecked arithmetic on lamports/balances/amounts.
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
                || trimmed.contains("shares")
                || trimmed.contains("reward"))
        {
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: 0,
                rule_id: "SOL-005".to_string(),
                chain: "Solana/Anchor".to_string(),
                severity: SecuritySeverity::High,
                title: "Potential unchecked arithmetic on financial variable [CASO-033]".to_string(),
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

        // SOL-007 (CASO-002): PDA `seeds = [...]` without `bump` constraint nearby.
        if trimmed.contains("seeds =") && !has_nearby_token_owned(&code_lines, idx, "bump", 5) {
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: raw_line.find("seeds").unwrap_or(0),
                rule_id: "SOL-007".to_string(),
                chain: "Solana/Anchor".to_string(),
                severity: SecuritySeverity::Medium,
                title: "PDA `seeds = [...]` without canonical `bump` verification [CASO-002]"
                    .to_string(),
                remediation:
                    "Add `bump` or `bump = account.bump` inside `#[account(...)]` to enforce the canonical PDA."
                        .to_string(),
            });
        }

        // SOL-009 (CASO-005): Pyth oracle price read without confidence interval bound check.
        if (trimmed.contains("get_price_no_older_than")
            || trimmed.contains("get_price_unchecked")
            || trimmed.contains("price_update.get_price"))
            && !has_nearby_any_token(&code_lines, idx, &["conf", "confidence"], 12)
        {
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: 0,
                rule_id: "SOL-009".to_string(),
                chain: "Solana/Anchor".to_string(),
                severity: SecuritySeverity::High,
                title: "Pyth oracle price used without confidence (`conf`) bound check [CASO-005]"
                    .to_string(),
                remediation:
                    "Enforce `price.conf * MAX_CONF_BPS <= price.price.unsigned_abs()` and reject stale or non-positive prices."
                        .to_string(),
            });
        }

        // SOL-010 (CASO-010): Token-2022 / `remaining_accounts` CPI without explicit program/account checks.
        if trimmed.contains("remaining_accounts")
            && !has_nearby_any_token(&code_lines, idx, &["owner", "key()", "require_keys_eq"], 8)
        {
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: raw_line.find("remaining_accounts").unwrap_or(0),
                rule_id: "SOL-010".to_string(),
                chain: "Solana/Anchor".to_string(),
                severity: SecuritySeverity::High,
                title: "`remaining_accounts` consumed without explicit owner/key check [CASO-010]"
                    .to_string(),
                remediation:
                    "Validate every remaining account's `key()` / `owner` (or resolve Token-2022 transfer-hook metas strictly)."
                        .to_string(),
            });
        }

        // SOL-011 (CASO-021): Donation attack — exact equality or threshold on live token vault balance `.amount`.
        if (trimmed.contains("vault.amount ==")
            || trimmed.contains("vault.amount >=")
            || trimmed.contains("treasury.amount ==")
            || trimmed.contains("_vault.amount =="))
            && !trimmed.starts_with("msg!")
        {
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: 0,
                rule_id: "SOL-011".to_string(),
                chain: "Solana/Anchor".to_string(),
                severity: SecuritySeverity::High,
                title:
                    "State logic relies on raw `vault.amount` (SPL donation attack freeze) [CASO-021]"
                        .to_string(),
                remediation:
                    "Track accounting in program state (e.g. `state.amount_raised`) instead of `vault.amount`, and avoid exact `==` goal checks."
                        .to_string(),
            });
        }

        // SOL-012 (CASO-024/026): Floating-point `f64`/`f32` math on-chain.
        if !trimmed.starts_with("use ")
            && (trimmed.contains(": f64")
                || trimmed.contains(": f32")
                || trimmed.contains("as f64")
                || trimmed.contains("as f32"))
        {
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: raw_line
                    .find("f64")
                    .or_else(|| raw_line.find("f32"))
                    .unwrap_or(0),
                rule_id: "SOL-012".to_string(),
                chain: "Solana/Anchor".to_string(),
                severity: SecuritySeverity::High,
                title: "Floating-point (`f64`/`f32`) math on-chain causes truncation/rounding loss [CASO-024/026]"
                    .to_string(),
                remediation:
                    "Use integer base units (`u64`/`u128`), multiply before dividing with `checked_*`, and convert back via `u64::try_from`."
                        .to_string(),
            });
        }

        // SOL-014 (CASO-013/027): Financial ix accepting `amount: u64` without `amount > 0` guard nearby.
        if trimmed.starts_with("pub fn ")
            && (trimmed.contains("invest")
                || trimmed.contains("stake")
                || trimmed.contains("deposit")
                || trimmed.contains("withdraw")
                || trimmed.contains("buy")
                || trimmed.contains("swap"))
            && trimmed.contains("amount: u64")
            && !has_forward_any_token(
                &code_lines,
                idx,
                &["amount > 0", "amount == 0", "amount != 0"],
                12,
            )
        {
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: raw_line.find("amount").unwrap_or(0),
                rule_id: "SOL-014".to_string(),
                chain: "Solana/Anchor".to_string(),
                severity: SecuritySeverity::Medium,
                title: "Financial instruction accepts `amount: u64` without `amount > 0` check [CASO-013/027]"
                    .to_string(),
                remediation:
                    "Add `require!(amount > 0, ErrorCode::InvalidAmount);` at the start of the instruction."
                        .to_string(),
            });
        }

        // SOL-015 (CASO-031/032/033): Multiple `#[error_code]`, `is_mutable: true`, or `println!`/`print!` on-chain.
        if trimmed.contains("#[error_code]") {
            error_code_count += 1;
            if error_code_count > 1 {
                findings.push(SecurityFinding {
                    path: path.to_path_buf(),
                    line: idx,
                    col: 0,
                    rule_id: "SOL-015".to_string(),
                    chain: "Solana/Anchor".to_string(),
                    severity: SecuritySeverity::Medium,
                    title: "Multiple `#[error_code]` enums collide at Anchor error code 6000 [CASO-032]"
                        .to_string(),
                    remediation: "Consolidate all program errors into a single `#[error_code]` enum."
                        .to_string(),
                });
            }
        }
        if trimmed.contains("println!(") || trimmed.contains("print!(") {
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: raw_line.find("print").unwrap_or(0),
                rule_id: "SOL-015".to_string(),
                chain: "Solana/Anchor".to_string(),
                severity: SecuritySeverity::Low,
                title: "`print!`/`println!` does not emit on-chain Solana logs [CASO-033]"
                    .to_string(),
                remediation: "Replace `print!`/`println!` with `msg!(...)`.".to_string(),
            });
        }
        if trimmed.contains("is_mutable: true") || trimmed.contains("is_mutable = true") {
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: 0,
                rule_id: "SOL-015".to_string(),
                chain: "Solana/Anchor".to_string(),
                severity: SecuritySeverity::Low,
                title: "Token metadata created with `is_mutable: true` [CASO-031]".to_string(),
                remediation:
                    "Verify if mutable metadata is intentional (use multisig update authority or set `is_mutable: false`)."
                        .to_string(),
            });
        }

        // SOL-016 (Checklist D): Division before multiplication (` / ` before ` * ` on same line).
        if let (Some(div_pos), Some(mul_pos)) = (trimmed.find(" / "), trimmed.find(" * "))
            && div_pos < mul_pos
            && !trimmed.starts_with("use ")
        {
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: div_pos,
                rule_id: "SOL-016".to_string(),
                chain: "Solana/Anchor".to_string(),
                severity: SecuritySeverity::Medium,
                title: "Division before multiplication loses integer precision (Checklist D)"
                    .to_string(),
                remediation:
                    "Multiply first in `u128` (`checked_mul`) before dividing (`checked_div`) to preserve precision."
                        .to_string(),
            });
        }

        // SOL-018 (CASO-029): Hardcoded secret key / `Keypair::from_bytes`.
        if trimmed.contains("Keypair::from_bytes(") || trimmed.contains("from_base58_string(") {
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: 0,
                rule_id: "SOL-018".to_string(),
                chain: "Solana/Anchor".to_string(),
                severity: SecuritySeverity::Critical,
                title: "Possible hardcoded keypair/secret key material in source [CASO-029]"
                    .to_string(),
                remediation:
                    "Never embed private keys in code or committed logs; load signers from secure environment/wallet."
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

    (findings, layouts, signatures)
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
// Solidity / EVM Static Security, Selector Collisions & Storage Slot Packing
// ============================================================================
fn analyze_solidity(
    path: &Path,
    content: &str,
) -> (
    Vec<SecurityFinding>,
    Vec<AccountLayoutReport>,
    Vec<SignatureEntry>,
) {
    let mut findings = Vec::new();
    let mut layouts = Vec::new();
    let raw_lines: Vec<&str> = content.lines().collect();
    let code_lines = strip_comments_and_strings(content, false);
    let (signatures, collision_findings) = extract_signatures_and_collisions(path, &code_lines);
    findings.extend(collision_findings);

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

        // EVM-008: `ecrecover(` without zero-address check nearby.
        if trimmed.contains("ecrecover(")
            && !has_forward_any_token(&code_lines, idx, &["address(0)", "ECDSA"], 8)
        {
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: raw_line.find("ecrecover").unwrap_or(0),
                rule_id: "EVM-008".to_string(),
                chain: "Solidity/EVM".to_string(),
                severity: SecuritySeverity::High,
                title: "`ecrecover()` without `!= address(0)` check (invalid sig returns zero address)"
                    .to_string(),
                remediation:
                    "Check `signer != address(0)` or prefer OpenZeppelin `ECDSA.recover` to guard against malleability."
                        .to_string(),
            });
        }

        // EVM-009: `abi.encodePacked(` with multiple arguments (dynamic hash collision risk).
        if let Some(pos) = trimmed.find("abi.encodePacked(")
            && trimmed[pos..].contains(',')
        {
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: raw_line.find("abi.encodePacked").unwrap_or(0),
                rule_id: "EVM-009".to_string(),
                chain: "Solidity/EVM".to_string(),
                severity: SecuritySeverity::Medium,
                title: "`abi.encodePacked()` with multiple arguments risks hash collisions"
                    .to_string(),
                remediation:
                    "Use `abi.encode(...)` when hashing multiple dynamic arguments (string/bytes/arrays)."
                        .to_string(),
            });
        }

        // EVM-010: Division before multiplication loses precision.
        if let (Some(div_pos), Some(mul_pos)) = (trimmed.find(" / "), trimmed.find(" * "))
            && div_pos < mul_pos
        {
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: div_pos,
                rule_id: "EVM-010".to_string(),
                chain: "Solidity/EVM".to_string(),
                severity: SecuritySeverity::Medium,
                title: "Division before multiplication causes integer precision loss".to_string(),
                remediation: "Multiply numerators before dividing (`(a * b) / c`).".to_string(),
            });
        }

        // EVM-011: Raw ERC20 `.transferFrom(` / `.approve(` without SafeERC20.
        if (trimmed.contains(".transferFrom(") || trimmed.contains(".approve("))
            && !trimmed.contains("safeTransferFrom")
            && !trimmed.contains("forceApprove")
            && !trimmed.contains("safeIncreaseAllowance")
        {
            findings.push(SecurityFinding {
                path: path.to_path_buf(),
                line: idx,
                col: 0,
                rule_id: "EVM-011".to_string(),
                chain: "Solidity/EVM".to_string(),
                severity: SecuritySeverity::Medium,
                title: "Raw ERC-20 `.transferFrom()`/`.approve()` without `SafeERC20`".to_string(),
                remediation:
                    "Use OpenZeppelin `SafeERC20` (`safeTransferFrom` / `forceApprove`) to handle non-standard tokens like USDT."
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

    (findings, layouts, signatures)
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

pub(crate) fn solidity_slot_bytes(ty: &str) -> Option<usize> {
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

fn has_nearby_any_token(lines: &[String], idx: usize, tokens: &[&str], radius: usize) -> bool {
    let start = idx.saturating_sub(radius);
    let end = (idx + radius + 1).min(lines.len());
    lines[start..end]
        .iter()
        .any(|l| tokens.iter().any(|tok| l.contains(tok)))
}

fn has_prior_tokens(lines: &[String], idx: usize, tokens: &[&str], lookback: usize) -> bool {
    let start = idx.saturating_sub(lookback);
    lines[start..=idx]
        .iter()
        .any(|l| tokens.iter().any(|tok| l.contains(tok)))
}

fn has_forward_any_token(lines: &[String], idx: usize, tokens: &[&str], lookahead: usize) -> bool {
    let end = (idx + lookahead + 1).min(lines.len());
    lines[idx..end]
        .iter()
        .any(|l| tokens.iter().any(|tok| l.contains(tok)))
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

    #[test]
    fn detects_solana_security_audit_db_cases_and_evm_v2_rules() {
        let solana = r#"
use anchor_lang::prelude::*;
use anchor_spl::token::TokenAccount;

#[derive(Accounts)]
pub struct Invest<'info> {
    #[account(mut)]
    pub user_token: Account<'info, TokenAccount>,
    #[account(mut)]
    pub vault: Account<'info, TokenAccount>,
}

#[program]
pub mod cubico_like {
    use super::*;
    pub fn invest(ctx: Context<Invest>, amount: u64, token_price: f64) -> Result<()> {
        let price = price_update.get_price_no_older_than(&clock, 60)?;
        let shares = amount / 100 * 50;
        if ctx.accounts.vault.amount == 1000 {
            println!("funded!");
        }
        for acc in ctx.remaining_accounts {
            let _ = acc;
        }
        Ok(())
    }
}

#[error_code]
pub enum ErrA { A }
#[error_code]
pub enum ErrB { B }
"#;
        let (sol_findings, _, sol_sigs) =
            analyze_source_full(&PathBuf::from("programs/vault/src/lib.rs"), solana);
        for rule in [
            "SOL-008", "SOL-009", "SOL-010", "SOL-011", "SOL-012", "SOL-013", "SOL-014", "SOL-015",
            "SOL-016",
        ] {
            assert!(
                sol_findings.iter().any(|f| f.rule_id == rule),
                "expected {rule} to trigger from solana-security-audit DB"
            );
        }
        assert!(
            sol_sigs
                .iter()
                .any(|s| s.name == "invest" && s.kind == "instruction")
        );

        let evm = r#"
pragma solidity 0.8.28;
contract Pool {
    function verify(bytes32 h, uint8 v, bytes32 r, bytes32 s) external pure returns (address) {
        bytes32 k = keccak256(abi.encodePacked(h, v));
        return ecrecover(k, v, r, s);
    }
    function pull(address token, address from, uint256 amt) external {
        uint256 fee = amt / 100 * 5;
        IERC20(token).transferFrom(from, address(this), fee);
    }
}
"#;
        let (evm_findings, _, evm_sigs) = analyze_source_full(&PathBuf::from("src/Pool.sol"), evm);
        for rule in ["EVM-008", "EVM-009", "EVM-010", "EVM-011"] {
            assert!(
                evm_findings.iter().any(|f| f.rule_id == rule),
                "expected {rule} to trigger"
            );
        }
        assert_eq!(evm_sigs.len(), 2);
    }
}

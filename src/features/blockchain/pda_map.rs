use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::features::blockchain::crypto::{
    anchor_discriminator, base58_decode, base58_encode, evm_selector, hex_encode, keccak256, sha256,
};
use crate::features::blockchain::{SecurityFinding, SecuritySeverity};

/// Parsed account field inside an Anchor `#[derive(Accounts)]` struct.
#[derive(Debug, Clone, Serialize)]
pub struct PdaAccountField {
    pub struct_name: String,
    pub field_name: String,
    pub field_type: String,
    pub path: PathBuf,
    pub line: usize,
    pub is_signer: bool,
    pub is_mut: bool,
    pub seeds: Option<String>,
    pub has_bump: bool,
    pub constraints: Vec<String>,
}

/// Per-instruction audit summary linking an Anchor `#[program]` handler, its 8-byte discriminator,
/// its `#[derive(Accounts)]` struct, its PDAs, and all `SOL-*` findings from the security DB.
#[derive(Debug, Clone, Serialize)]
pub struct InstructionAudit {
    pub name: String,
    pub accounts_struct: Option<String>,
    pub path: PathBuf,
    pub line: usize,
    pub end_line: usize,
    pub discriminator_hex: String,
    pub discriminator_bytes: String,
    pub pda_count: usize,
    pub signer_count: usize,
    pub finding_ids: Vec<String>,
    pub status: String, // "PASS" | "WARN" | "FAIL"
}

#[derive(Debug, Clone)]
struct AccountsStructSpan {
    path: PathBuf,
    start_line: usize,
    end_line: usize,
    fields: Vec<PdaAccountField>,
}

/// Extracts Anchor `#[derive(Accounts)]` fields/PDAs and evaluates every Anchor instruction (`ix`)
/// against the security findings discovered by the `solana-security-audit` rule engine.
pub fn build_ix_and_pda_map(
    rust_files: &[(PathBuf, Vec<String>)],
    findings: &[SecurityFinding],
) -> (Vec<InstructionAudit>, Vec<PdaAccountField>) {
    let mut struct_map: HashMap<String, AccountsStructSpan> = HashMap::new();
    let mut all_pdas: Vec<PdaAccountField> = Vec::new();

    // Pass 1: parse every `#[derive(Accounts)]` struct across the workspace.
    for (path, lines) in rust_files {
        let mut idx = 0usize;
        while idx < lines.len() {
            let t = lines[idx].trim();
            if t.contains("derive(")
                && t.contains("Accounts")
                && let Some((name, span)) = parse_accounts_struct(path, lines, idx)
            {
                all_pdas.extend(span.fields.iter().cloned());
                let next_idx = span.end_line + 1;
                struct_map.insert(name, span);
                idx = next_idx;
                continue;
            }
            idx += 1;
        }
    }

    // Pass 2: parse every Anchor instruction (`pub fn <ix>(ctx: Context<AccountsStruct>, ...)`).
    let mut instructions: Vec<InstructionAudit> = Vec::new();
    for (path, lines) in rust_files {
        let mut idx = 0usize;
        while idx < lines.len() {
            let t = lines[idx].trim();
            if let Some(rest) = t.strip_prefix("pub fn ") {
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                let mut sig = t.to_string();
                let mut sig_end = idx;
                while !sig.contains('{') && sig_end + 1 < lines.len() && sig_end < idx + 6 {
                    sig_end += 1;
                    sig.push(' ');
                    sig.push_str(lines[sig_end].trim());
                }
                if !name.is_empty() && sig.contains("Context<") {
                    let accounts_struct = extract_context_struct_name(&sig);
                    let end_line = find_block_end(lines, idx);
                    let (_, disc_hex, disc_bytes) = anchor_discriminator("global", &name);

                    let mut matched_ids: Vec<String> = Vec::new();
                    let mut worst: Option<SecuritySeverity> = None;

                    // Findings inside the instruction handler body.
                    for f in findings {
                        if f.path == *path && f.line >= idx && f.line <= end_line {
                            if !matched_ids.contains(&f.rule_id) {
                                matched_ids.push(f.rule_id.clone());
                            }
                            worst = Some(match worst {
                                Some(w) => w.min(f.severity),
                                None => f.severity,
                            });
                        }
                    }

                    // Findings inside the linked `#[derive(Accounts)]` struct.
                    let (pda_count, signer_count) = if let Some(acc_name) = &accounts_struct
                        && let Some(span) = struct_map.get(acc_name)
                    {
                        for f in findings {
                            if f.path == span.path
                                && f.line >= span.start_line
                                && f.line <= span.end_line
                            {
                                if !matched_ids.contains(&f.rule_id) {
                                    matched_ids.push(f.rule_id.clone());
                                }
                                worst = Some(match worst {
                                    Some(w) => w.min(f.severity),
                                    None => f.severity,
                                });
                            }
                        }
                        let pdas = span.fields.iter().filter(|f| f.seeds.is_some()).count();
                        let signers = span.fields.iter().filter(|f| f.is_signer).count();
                        (pdas, signers)
                    } else {
                        (0, 0)
                    };

                    let status = match worst {
                        Some(SecuritySeverity::Critical | SecuritySeverity::High) => "FAIL",
                        Some(SecuritySeverity::Medium | SecuritySeverity::Low) => "WARN",
                        None => "PASS",
                    }
                    .to_string();

                    instructions.push(InstructionAudit {
                        name,
                        accounts_struct,
                        path: path.clone(),
                        line: idx,
                        end_line,
                        discriminator_hex: disc_hex,
                        discriminator_bytes: disc_bytes,
                        pda_count,
                        signer_count,
                        finding_ids: matched_ids,
                        status,
                    });
                    idx = end_line + 1;
                    continue;
                }
            }
            idx += 1;
        }
    }

    (instructions, all_pdas)
}

fn parse_accounts_struct(
    path: &Path,
    lines: &[String],
    derive_line: usize,
) -> Option<(String, AccountsStructSpan)> {
    let mut struct_line = None;
    let mut struct_name = String::new();
    for (offset, line) in lines.iter().enumerate().skip(derive_line + 1).take(6) {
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
    let end = find_block_end(lines, start);

    let mut fields = Vec::new();
    let mut pending_attrs = String::new();

    for (line_idx, line) in lines.iter().enumerate().take(end).skip(start + 1) {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if t.starts_with('#')
            || (!t.contains(':') && !pending_attrs.is_empty())
            || t.starts_with("seeds")
            || t.starts_with("bump")
            || t.starts_with("init")
            || t.starts_with("mut")
            || t.starts_with("payer")
            || t.starts_with("space")
            || t.starts_with("has_one")
            || t.starts_with("token::")
            || t.starts_with("associated_token::")
            || t.starts_with("close")
            || t.starts_with("constraint")
            || t.starts_with("address")
            || t == ")]"
        {
            pending_attrs.push(' ');
            pending_attrs.push_str(t);
            continue;
        }
        if let Some((lhs, rhs)) = t.split_once(':') {
            let fname = lhs.trim().trim_start_matches("pub ").trim().to_string();
            let ftype = rhs.trim().trim_end_matches(',').trim().to_string();
            if fname.is_empty() || !fname.chars().all(|c| c.is_alphanumeric() || c == '_') {
                pending_attrs.clear();
                continue;
            }

            let seeds = extract_seeds_expr(&pending_attrs);
            let has_bump = pending_attrs.contains("bump");
            let is_mut = pending_attrs.contains("mut") || pending_attrs.contains("init");
            let is_signer = ftype.contains("Signer<") || ftype == "Signer";

            let mut constraints = Vec::new();
            for tag in [
                "init_if_needed",
                "init",
                "mut",
                "bump",
                "has_one",
                "token::mint",
                "token::authority",
                "close =",
                "address =",
            ] {
                if pending_attrs.contains(tag) {
                    if tag == "init" && pending_attrs.contains("init_if_needed") {
                        continue;
                    }
                    constraints.push(tag.trim_end_matches(" =").to_string());
                }
            }

            fields.push(PdaAccountField {
                struct_name: struct_name.clone(),
                field_name: fname,
                field_type: ftype,
                path: path.to_path_buf(),
                line: line_idx,
                is_signer,
                is_mut,
                seeds,
                has_bump,
                constraints,
            });
            pending_attrs.clear();
        }
    }

    Some((
        struct_name,
        AccountsStructSpan {
            path: path.to_path_buf(),
            start_line: derive_line,
            end_line: end,
            fields,
        },
    ))
}

fn extract_seeds_expr(attrs: &str) -> Option<String> {
    let idx = attrs.find("seeds")?;
    let after = &attrs[idx..];
    let lb = after.find('[')?;
    let rb = after[lb..].find(']')?;
    let inner = after[lb..=lb + rb]
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    Some(inner)
}

fn extract_context_struct_name(sig: &str) -> Option<String> {
    let idx = sig.find("Context<")?;
    let rest = &sig[idx + 8..];
    let inner = rest.split('>').next()?;
    let candidate = inner.rsplit(',').next().unwrap_or(inner).trim();
    let name: String = candidate
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_')
        .collect();
    if name.is_empty() { None } else { Some(name) }
}

fn find_block_end(lines: &[String], start_line: usize) -> usize {
    let mut depth = 0i32;
    let mut saw_open = false;
    for (idx, line) in lines.iter().enumerate().skip(start_line) {
        let opens = line.matches('{').count() as i32;
        let closes = line.matches('}').count() as i32;
        if opens > 0 {
            saw_open = true;
        }
        depth += opens - closes;
        if saw_open && depth <= 0 {
            return idx;
        }
    }
    lines.len().saturating_sub(1)
}

// ============================================================================
// Offline Web3 Calculator / Unit & Encoding Converter
// ============================================================================
/// Evaluates Web3 unit conversions, Keccak-256 EVM selectors, Anchor 8-byte discriminators,
/// Hex <-> Decimal, and Base58 encoding/decoding completely offline.
pub fn evaluate_web3_converter(raw_input: &str) -> Vec<(String, String)> {
    let input = raw_input.trim();
    if input.is_empty() {
        return vec![
            (
                "Examples".to_string(),
                "Try any of the formats below:".to_string(),
            ),
            (
                "SOL <-> lamports".to_string(),
                "1.5 sol   |   500000000 lamports".to_string(),
            ),
            (
                "ETH <-> gwei/wei".to_string(),
                "0.25 eth  |   25 gwei  |  1000000000000000000 wei".to_string(),
            ),
            (
                "EVM Selector".to_string(),
                "transfer(address,uint256)".to_string(),
            ),
            (
                "Anchor Disc.".to_string(),
                "global:initialize   |   account:Vault".to_string(),
            ),
            (
                "Hex / Dec / B58".to_string(),
                "0xa9059cbb  |  42  |  11111111111111111111111111111111".to_string(),
            ),
        ];
    }

    let mut out = Vec::new();
    let lower = input.to_lowercase();

    // 1. Anchor discriminator (`global:...`, `account:...`, or `ix:...`)
    if let Some(rest) = input
        .strip_prefix("global:")
        .or_else(|| input.strip_prefix("ix:"))
    {
        let name = rest.trim();
        let (_, hex, arr) = anchor_discriminator("global", name);
        let full = hex_encode(&sha256(format!("global:{name}").as_bytes()));
        out.push(("Anchor Instruction".to_string(), format!("global:{name}")));
        out.push(("Discriminator (hex)".to_string(), hex));
        out.push(("Discriminator (bytes)".to_string(), arr));
        out.push(("SHA-256 (full)".to_string(), full));
        return out;
    }
    if let Some(rest) = input.strip_prefix("account:") {
        let name = rest.trim();
        let (_, hex, arr) = anchor_discriminator("account", name);
        out.push(("Anchor Account".to_string(), format!("account:{name}")));
        out.push(("Discriminator (hex)".to_string(), hex));
        out.push(("Discriminator (bytes)".to_string(), arr));
        return out;
    }

    // 2. EVM ABI signature (`foo(address,uint256)`)
    if input.contains('(') && input.ends_with(')') && !input.contains(' ') {
        let (_, sel) = evm_selector(input);
        let topic = hex_encode(&keccak256(input.as_bytes()));
        out.push(("ABI Signature".to_string(), input.to_string()));
        out.push(("4-Byte Selector".to_string(), sel));
        out.push(("Keccak-256 Topic0".to_string(), topic));
        return out;
    }

    // 3. Unit-suffixed amounts: SOL, lamports, ETH, gwei, wei
    let parts: Vec<&str> = lower.split_whitespace().collect();
    if parts.len() == 2
        && let Some(val_str) = parts.first()
        && let Some(&unit) = parts.get(1)
    {
        match unit {
            "sol" => {
                if let Some(lamports) = parse_decimal_scaled(val_str, 9) {
                    out.push(("Input".to_string(), format!("{val_str} SOL")));
                    out.push(("Lamports".to_string(), format!("{lamports}")));
                    out.push(("Hex".to_string(), format!("0x{lamports:x}")));
                    return out;
                }
            }
            "lamport" | "lamports" => {
                if let Ok(lamports) = val_str.replace('_', "").parse::<u128>() {
                    out.push(("Lamports".to_string(), format!("{lamports}")));
                    out.push(("SOL".to_string(), format_scaled_u128(lamports, 9)));
                    out.push(("Hex".to_string(), format!("0x{lamports:x}")));
                    return out;
                }
            }
            "eth" | "ether" => {
                if let Some(wei) = parse_decimal_scaled(val_str, 18) {
                    out.push(("Input".to_string(), format!("{val_str} ETH")));
                    out.push(("Gwei".to_string(), format_scaled_u128(wei, 9)));
                    out.push(("Wei".to_string(), format!("{wei}")));
                    out.push(("Hex (wei)".to_string(), format!("0x{wei:x}")));
                    return out;
                }
            }
            "gwei" => {
                if let Some(wei) = parse_decimal_scaled(val_str, 9) {
                    out.push(("Input".to_string(), format!("{val_str} gwei")));
                    out.push(("Wei".to_string(), format!("{wei}")));
                    out.push(("ETH".to_string(), format_scaled_u128(wei, 18)));
                    return out;
                }
            }
            "wei" => {
                if let Ok(wei) = val_str.replace('_', "").parse::<u128>() {
                    out.push(("Wei".to_string(), format!("{wei}")));
                    out.push(("Gwei".to_string(), format_scaled_u128(wei, 9)));
                    out.push(("ETH".to_string(), format_scaled_u128(wei, 18)));
                    out.push(("Hex".to_string(), format!("0x{wei:x}")));
                    return out;
                }
            }
            _ => {}
        }
    }

    // 4. Hexadecimal input (`0x...`)
    if let Some(hex_digits) = lower.strip_prefix("0x") {
        if let Ok(n) = u128::from_str_radix(hex_digits, 16) {
            out.push(("Decimal".to_string(), format!("{n}")));
            out.push(("Binary".to_string(), format!("0b{n:b}")));
            out.push(("As SOL (lamports)".to_string(), format_scaled_u128(n, 9)));
            out.push(("As ETH (wei)".to_string(), format_scaled_u128(n, 18)));
        }
        if hex_digits.len().is_multiple_of(2)
            && !hex_digits.is_empty()
            && let Some(bytes) = decode_hex_bytes(hex_digits)
        {
            out.push(("Byte Length".to_string(), format!("{} bytes", bytes.len())));
            out.push(("Base58".to_string(), base58_encode(&bytes)));
            if let Ok(utf8) = std::str::from_utf8(&bytes)
                && utf8.chars().all(|c| !c.is_control())
            {
                out.push(("UTF-8".to_string(), utf8.to_string()));
            }
        }
        if !out.is_empty() {
            return out;
        }
    }

    // 5. Plain unsigned integer
    if let Ok(n) = input.replace('_', "").parse::<u128>() {
        out.push(("Decimal".to_string(), format!("{n}")));
        out.push(("Hex".to_string(), format!("0x{n:x}")));
        out.push(("As SOL (if lamports)".to_string(), format_scaled_u128(n, 9)));
        out.push(("As ETH (if wei)".to_string(), format_scaled_u128(n, 18)));
        return out;
    }

    // 6. Base58 decode (e.g. Solana Pubkey) + UTF-8 hashes
    if let Some(decoded) = base58_decode(input)
        && decoded.len() >= 16
    {
        let label = if decoded.len() == 32 {
            "32 bytes (Valid Solana Pubkey)"
        } else {
            "Decoded Base58 bytes"
        };
        out.push((
            "Base58 Info".to_string(),
            format!("{} ({} B)", label, decoded.len()),
        ));
        out.push(("Hex".to_string(), hex_encode(&decoded)));
    }
    out.push((
        "UTF-8 -> Base58".to_string(),
        base58_encode(input.as_bytes()),
    ));
    out.push((
        "Keccak-256".to_string(),
        hex_encode(&keccak256(input.as_bytes())),
    ));
    out.push(("SHA-256".to_string(), hex_encode(&sha256(input.as_bytes()))));
    out
}

fn parse_decimal_scaled(s: &str, decimals: u32) -> Option<u128> {
    let clean = s.replace('_', "");
    let (int_part, frac_part) = match clean.split_once('.') {
        Some((i, f)) => (i, f),
        None => (clean.as_str(), ""),
    };
    let int_val = if int_part.is_empty() {
        0u128
    } else {
        int_part.parse::<u128>().ok()?
    };
    let scale = 10u128.checked_pow(decimals)?;
    let mut total = int_val.checked_mul(scale)?;
    if !frac_part.is_empty() {
        let taken: String = frac_part.chars().take(decimals as usize).collect();
        let pad = (decimals as usize).saturating_sub(taken.len());
        let frac_val = taken.parse::<u128>().ok()?;
        let frac_scaled = frac_val.checked_mul(10u128.checked_pow(pad as u32)?)?;
        total = total.checked_add(frac_scaled)?;
    }
    Some(total)
}

fn format_scaled_u128(val: u128, decimals: u32) -> String {
    let scale = 10u128.pow(decimals);
    let whole = val / scale;
    let rem = val % scale;
    if rem == 0 {
        return format!("{whole}");
    }
    let frac = format!("{rem:0width$}", width = decimals as usize);
    let trimmed = frac.trim_end_matches('0');
    format!("{whole}.{trimmed}")
}

fn decode_hex_bytes(hex: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(hex.len() / 2);
    let bytes = hex.as_bytes();
    for pair in bytes.as_chunks::<2>().0 {
        let s = std::str::from_utf8(pair).ok()?;
        out.push(u8::from_str_radix(s, 16).ok()?);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_sol_eth_and_anchor_discriminators_precisely() {
        let sol = evaluate_web3_converter("1.5 sol");
        assert!(sol.iter().any(|(_, v)| v == "1500000000"));

        let eth = evaluate_web3_converter("0.25 eth");
        assert!(eth.iter().any(|(_, v)| v == "250000000000000000"));

        let disc = evaluate_web3_converter("global:initialize");
        assert!(disc.iter().any(|(_, v)| v == "0xafaf6d1f0d989bed"));

        let sel = evaluate_web3_converter("transfer(address,uint256)");
        assert!(sel.iter().any(|(_, v)| v == "0xa9059cbb"));
    }
}

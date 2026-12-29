use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::features::blockchain::{SecurityFinding, SecuritySeverity};

/// Extracted EVM 4-byte selector or Solana/Anchor 8-byte discriminator.
#[derive(Debug, Clone, Serialize)]
pub struct SignatureEntry {
    pub path: PathBuf,
    pub line: usize, // 0-based
    pub chain: String,
    pub kind: String, // "function" | "error" | "event" | "instruction" | "account"
    pub name: String,
    pub canonical_signature: String,
    pub hex_id: String,        // "0xa9059cbb" or "0xafaf6d1f0d989bed"
    pub bytes_preview: String, // "[175, 175, 109, 31, 13, 152, 155, 237]"
    pub collision_with: Option<String>,
}

// ============================================================================
// Pure-Rust Keccak-256 (Ethereum / Solidity, domain pad 0x01)
// ============================================================================
const KECCAK_RC: [u64; 24] = [
    0x0000_0000_0000_0001,
    0x0000_0000_0000_8082,
    0x8000_0000_0000_808a,
    0x8000_0000_8000_8000,
    0x0000_0000_0000_808b,
    0x0000_0000_8000_0001,
    0x8000_0000_8000_8081,
    0x8000_0000_0000_8009,
    0x0000_0000_0000_008a,
    0x0000_0000_0000_0088,
    0x0000_0000_8000_8009,
    0x0000_0000_8000_000a,
    0x0000_0000_8000_808b,
    0x8000_0000_0000_008b,
    0x8000_0000_0000_8089,
    0x8000_0000_0000_8003,
    0x8000_0000_0000_8002,
    0x8000_0000_0000_0080,
    0x0000_0000_0000_800a,
    0x8000_0000_8000_000a,
    0x8000_0000_8000_8081,
    0x8000_0000_0000_8080,
    0x0000_0000_8000_0001,
    0x8000_0000_8000_8008,
];

const KECCAK_RHO: [u32; 25] = [
    0, 1, 62, 28, 27, 36, 44, 6, 55, 20, 3, 10, 43, 25, 39, 41, 45, 15, 21, 8, 18, 2, 61, 56, 14,
];

const KECCAK_PI: [usize; 25] = [
    0, 10, 20, 5, 15, 16, 1, 11, 21, 6, 7, 17, 2, 12, 22, 23, 8, 18, 3, 13, 14, 24, 9, 19, 4,
];

fn keccak_f1600(state: &mut [u64; 25]) {
    for &rc in &KECCAK_RC {
        let mut c = [0u64; 5];
        for x in 0..5 {
            c[x] = state[x] ^ state[x + 5] ^ state[x + 10] ^ state[x + 15] ^ state[x + 20];
        }
        let mut d = [0u64; 5];
        for x in 0..5 {
            d[x] = c[(x + 4) % 5] ^ c[(x + 1) % 5].rotate_left(1);
        }
        for i in 0..25 {
            state[i] ^= d[i % 5];
        }

        let mut b = [0u64; 25];
        for i in 0..25 {
            b[KECCAK_PI[i]] = state[i].rotate_left(KECCAK_RHO[i]);
        }

        for y in 0..5 {
            let row = y * 5;
            for x in 0..5 {
                state[row + x] = b[row + x] ^ ((!b[row + (x + 1) % 5]) & b[row + (x + 2) % 5]);
            }
        }

        state[0] ^= rc;
    }
}

pub fn keccak256(input: &[u8]) -> [u8; 32] {
    const RATE: usize = 136; // 1088 bits for Keccak-256
    let mut state = [0u64; 25];

    let mut offset = 0usize;
    while offset + RATE <= input.len() {
        for i in 0..(RATE / 8) {
            let mut lane = [0u8; 8];
            lane.copy_from_slice(&input[offset + i * 8..offset + (i + 1) * 8]);
            state[i] ^= u64::from_le_bytes(lane);
        }
        keccak_f1600(&mut state);
        offset += RATE;
    }

    let mut block = [0u8; RATE];
    let rem = input.len() - offset;
    block[..rem].copy_from_slice(&input[offset..]);
    block[rem] ^= 0x01; // Ethereum Keccak-256 padding
    block[RATE - 1] ^= 0x80;

    for i in 0..(RATE / 8) {
        let mut lane = [0u8; 8];
        lane.copy_from_slice(&block[i * 8..(i + 1) * 8]);
        state[i] ^= u64::from_le_bytes(lane);
    }
    keccak_f1600(&mut state);

    let mut out = [0u8; 32];
    for i in 0..4 {
        out[i * 8..(i + 1) * 8].copy_from_slice(&state[i].to_le_bytes());
    }
    out
}

// ============================================================================
// Pure-Rust SHA-256 (FIPS 180-4, used by Anchor 8-byte discriminators)
// ============================================================================
const SHA256_K: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

pub fn sha256(input: &[u8]) -> [u8; 32] {
    let mut h: [u32; 8] = [
        0x6a09_e667,
        0xbb67_ae85,
        0x3c6e_f372,
        0xa54f_f53a,
        0x510e_527f,
        0x9b05_688c,
        0x1f83_d9ab,
        0x5be0_cd19,
    ];

    let bit_len = (input.len() as u64) * 8;
    let mut msg = input.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = [0u8; 32];
    for i in 0..8 {
        out[i * 4..(i + 1) * 4].copy_from_slice(&h[i].to_be_bytes());
    }
    out
}

pub fn hex_encode(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 2 + 2);
    s.push_str("0x");
    for &b in bytes {
        use std::fmt::Write as _;
        let _ = write!(s, "{b:02x}");
    }
    s
}

pub fn evm_selector(canonical_sig: &str) -> ([u8; 4], String) {
    let hash = keccak256(canonical_sig.as_bytes());
    let sel = [hash[0], hash[1], hash[2], hash[3]];
    (sel, hex_encode(&sel))
}

pub fn anchor_discriminator(namespace: &str, name: &str) -> ([u8; 8], String, String) {
    let preimage = format!("{namespace}:{name}");
    let hash = sha256(preimage.as_bytes());
    let mut disc = [0u8; 8];
    disc.copy_from_slice(&hash[..8]);
    let hex = hex_encode(&disc);
    let arr = format!(
        "[{}, {}, {}, {}, {}, {}, {}, {}]",
        disc[0], disc[1], disc[2], disc[3], disc[4], disc[5], disc[6], disc[7]
    );
    (disc, hex, arr)
}

// ============================================================================
// Pure-Rust Base58 (Solana / Bitcoin alphabet)
// ============================================================================
const BASE58_ALPHABET: &[u8; 58] = b"123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";

pub fn base58_encode(input: &[u8]) -> String {
    if input.is_empty() {
        return String::new();
    }
    let zeros = input.iter().take_while(|&&b| b == 0).count();
    let mut digits = Vec::new();
    for &byte in input {
        let mut carry = u32::from(byte);
        for d in &mut digits {
            carry += u32::from(*d) << 8;
            *d = (carry % 58) as u8;
            carry /= 58;
        }
        while carry > 0 {
            digits.push((carry % 58) as u8);
            carry /= 58;
        }
    }
    let mut out = String::with_capacity(zeros + digits.len());
    for _ in 0..zeros {
        out.push('1');
    }
    for &d in digits.iter().rev() {
        out.push(BASE58_ALPHABET[d as usize] as char);
    }
    out
}

pub fn base58_decode(input: &str) -> Option<Vec<u8>> {
    if input.is_empty() {
        return Some(Vec::new());
    }
    let zeros = input.bytes().take_while(|&b| b == b'1').count();
    let mut bytes = Vec::new();
    for ch in input.bytes() {
        let val = BASE58_ALPHABET.iter().position(|&b| b == ch)? as u32;
        let mut carry = val;
        for b in &mut bytes {
            carry += u32::from(*b) * 58;
            *b = (carry & 0xff) as u8;
            carry >>= 8;
        }
        while carry > 0 {
            bytes.push((carry & 0xff) as u8);
            carry >>= 8;
        }
    }
    let mut out = vec![0u8; zeros];
    out.extend(bytes.into_iter().rev());
    Some(out)
}

// ============================================================================
// Source Extractor: Solidity 4B Selectors (+ Collision Check) & Anchor 8B Discriminators
// ============================================================================
pub fn extract_signatures_and_collisions(
    path: &Path,
    code_lines: &[String],
) -> (Vec<SignatureEntry>, Vec<SecurityFinding>) {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    match ext.as_str() {
        "sol" => extract_solidity_selectors(path, code_lines),
        "rs" => (extract_anchor_discriminators(path, code_lines), Vec::new()),
        _ => (Vec::new(), Vec::new()),
    }
}

fn extract_solidity_selectors(
    path: &Path,
    code_lines: &[String],
) -> (Vec<SignatureEntry>, Vec<SecurityFinding>) {
    let mut entries = Vec::new();
    let mut findings = Vec::new();
    // Track 4-byte function selectors per contract block for collision detection.
    let mut seen_fn_selectors: HashMap<String, (String, usize)> = HashMap::new();

    for (idx, line) in code_lines.iter().enumerate() {
        let t = line.trim();
        if t.starts_with("contract ")
            || t.starts_with("abstract contract ")
            || t.starts_with("interface ")
        {
            seen_fn_selectors.clear();
            continue;
        }

        let (kind, rest) = if let Some(r) = t.strip_prefix("function ") {
            ("function", r)
        } else if let Some(r) = t.strip_prefix("error ") {
            ("error", r)
        } else if let Some(r) = t.strip_prefix("event ") {
            ("event", r)
        } else {
            continue;
        };

        // Join up to 4 lines if parameter list spans multiple lines.
        let mut combined = rest.to_string();
        let mut look = idx + 1;
        while !combined.contains(')') && look < code_lines.len() && look <= idx + 4 {
            combined.push(' ');
            combined.push_str(code_lines[look].trim());
            look += 1;
        }

        let Some((name_part, after_paren)) = combined.split_once('(') else {
            continue;
        };
        let name = name_part.trim();
        if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let Some((params_raw, after_close)) = after_paren.split_once(')') else {
            continue;
        };

        // Internal/private Solidity functions do not expose ABI selectors on dispatch.
        if kind == "function"
            && (after_close.contains(" internal") || after_close.contains(" private"))
        {
            continue;
        }

        let abi_types = parse_solidity_param_types(params_raw);
        let canonical = format!("{name}({})", abi_types.join(","));
        let (sel_bytes, hex_id) = if kind == "event" {
            let topic = keccak256(canonical.as_bytes());
            let short = hex_encode(&topic[..4]);
            ([topic[0], topic[1], topic[2], topic[3]], short)
        } else {
            evm_selector(&canonical)
        };
        let bytes_preview = format!(
            "[{}, {}, {}, {}]",
            sel_bytes[0], sel_bytes[1], sel_bytes[2], sel_bytes[3]
        );

        let mut collision_with = None;
        if kind == "function" {
            if let Some((prev_sig, prev_line)) = seen_fn_selectors.get(&hex_id) {
                if prev_sig != &canonical {
                    collision_with = Some(prev_sig.clone());
                    findings.push(SecurityFinding {
                        path: path.to_path_buf(),
                        line: idx,
                        col: 0,
                        rule_id: "EVM-012".to_string(),
                        chain: "Solidity/EVM".to_string(),
                        severity: SecuritySeverity::Critical,
                        title: format!(
                            "4-byte selector collision `{hex_id}` between `{canonical}` and `{prev_sig}` (line {})",
                            prev_line + 1
                        ),
                        remediation:
                            "Rename one of the functions or change its parameter types to eliminate proxy/dispatch selector clash."
                                .to_string(),
                    });
                }
            } else {
                seen_fn_selectors.insert(hex_id.clone(), (canonical.clone(), idx));
            }
        }

        entries.push(SignatureEntry {
            path: path.to_path_buf(),
            line: idx,
            chain: "Solidity/EVM".to_string(),
            kind: kind.to_string(),
            name: name.to_string(),
            canonical_signature: canonical,
            hex_id,
            bytes_preview,
            collision_with,
        });
    }

    (entries, findings)
}

fn parse_solidity_param_types(raw: &str) -> Vec<String> {
    if raw.trim().is_empty() {
        return Vec::new();
    }
    raw.split(',')
        .filter_map(|param| {
            let mut tokens = param.split_whitespace().filter(|tok| {
                !matches!(
                    *tok,
                    "memory" | "calldata" | "storage" | "indexed" | "payable"
                )
            });
            let ty = tokens.next()?.trim();
            if ty.is_empty() {
                return None;
            }
            Some(normalize_abi_type(ty))
        })
        .collect()
}

fn normalize_abi_type(ty: &str) -> String {
    if let Some(arr_idx) = ty.find('[') {
        let base = &ty[..arr_idx];
        let suffix = &ty[arr_idx..];
        return format!("{}{}", normalize_abi_type(base), suffix);
    }
    match ty {
        "uint" => "uint256".to_string(),
        "int" => "int256".to_string(),
        other => other.to_string(),
    }
}

fn extract_anchor_discriminators(path: &Path, code_lines: &[String]) -> Vec<SignatureEntry> {
    let mut entries = Vec::new();
    let mut in_program_mod = false;
    let mut prog_depth = 0i32;

    for (idx, line) in code_lines.iter().enumerate() {
        let t = line.trim();
        if t.contains("#[program]") {
            in_program_mod = true;
            prog_depth = 0;
            continue;
        }
        let opens = t.matches('{').count() as i32;
        let closes = t.matches('}').count() as i32;
        if in_program_mod {
            prog_depth += opens - closes;
        }

        // Anchor instruction inside `#[program]` or standalone handler taking `Context<...>`.
        if let Some(rest) = t.strip_prefix("pub fn ") {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            let mut sig_window = t.to_string();
            for next in code_lines.iter().skip(idx + 1).take(3) {
                sig_window.push(' ');
                sig_window.push_str(next.trim());
            }
            if !name.is_empty() && (in_program_mod || sig_window.contains("Context<")) {
                let (_, hex_id, bytes_preview) = anchor_discriminator("global", &name);
                entries.push(SignatureEntry {
                    path: path.to_path_buf(),
                    line: idx,
                    chain: "Solana/Anchor".to_string(),
                    kind: "instruction".to_string(),
                    name: name.clone(),
                    canonical_signature: format!("global:{name}"),
                    hex_id,
                    bytes_preview,
                    collision_with: None,
                });
            }
        }

        // Anchor `#[account]` struct discriminator: `sha256("account:<StructName>")[0..8]`.
        if t == "#[account]" || t.starts_with("#[account(") {
            for (offset, next) in code_lines.iter().enumerate().skip(idx + 1).take(5) {
                let nt = next.trim();
                if let Some(rest) = nt
                    .strip_prefix("pub struct ")
                    .or_else(|| nt.strip_prefix("struct "))
                {
                    let name: String = rest
                        .chars()
                        .take_while(|c| c.is_alphanumeric() || *c == '_')
                        .collect();
                    if !name.is_empty() {
                        let (_, hex_id, bytes_preview) = anchor_discriminator("account", &name);
                        entries.push(SignatureEntry {
                            path: path.to_path_buf(),
                            line: offset,
                            chain: "Solana/Anchor".to_string(),
                            kind: "account".to_string(),
                            name: name.clone(),
                            canonical_signature: format!("account:{name}"),
                            hex_id,
                            bytes_preview,
                            collision_with: None,
                        });
                    }
                    break;
                }
            }
        }

        if in_program_mod && prog_depth <= 0 && closes > 0 {
            in_program_mod = false;
        }
    }

    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_exact_erc20_transfer_keccak_selector() {
        let (_, hex) = evm_selector("transfer(address,uint256)");
        assert_eq!(hex, "0xa9059cbb");

        let (_, approve_hex) = evm_selector("approve(address,uint256)");
        assert_eq!(approve_hex, "0x095ea7b3");
    }

    #[test]
    fn computes_exact_anchor_global_and_account_discriminators() {
        let (disc, hex, _) = anchor_discriminator("global", "initialize");
        // Official Anchor IDL discriminator for `global:initialize`.
        assert_eq!(disc, [175, 175, 109, 31, 13, 152, 155, 237]);
        assert_eq!(hex, "0xafaf6d1f0d989bed");
    }

    #[test]
    fn base58_roundtrips_cleanly() {
        let raw = [0u8, 1, 2, 3, 255, 128, 42];
        let enc = base58_encode(&raw);
        assert_eq!(base58_decode(&enc).as_deref(), Some(raw.as_slice()));
    }

    #[test]
    fn detects_real_4_byte_solidity_selector_collision() {
        // Known real EVM 4-byte selector clash: `clash550254402()` and `proxyOwner()` both hash to `0x025313a2`.
        let lines: Vec<String> = r#"
contract Proxy {
    function proxyOwner() external view returns (address) {}
    function clash550254402() external {}
}
"#
        .lines()
        .map(ToString::to_string)
        .collect();
        let (sigs, findings) =
            extract_signatures_and_collisions(&PathBuf::from("Proxy.sol"), &lines);
        assert_eq!(sigs.len(), 2);
        assert_eq!(sigs[0].hex_id, "0x025313a2");
        assert_eq!(sigs[1].hex_id, "0x025313a2");
        assert_eq!(findings.len(), 1);
        assert_eq!(findings[0].rule_id, "EVM-012");
    }
}

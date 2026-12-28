use crate::features::blockchain::analyzer::solidity_slot_bytes;
use crate::features::editor::buffer::Document;

/// Applies a deterministic, single-undo-step Quick-Fix for a supported Web3 security rule on `target_line`.
/// Returns a human-readable summary if a fix was applied.
pub fn apply_web3_quick_fix(
    doc: &mut Document,
    target_line: usize,
    rule_id: &str,
) -> Option<String> {
    if target_line >= doc.line_count() {
        return None;
    }
    let raw_line = doc.rope.line(target_line).to_string();
    let line_no_nl = raw_line.trim_end_matches(['\r', '\n']);
    let indent: String = line_no_nl
        .chars()
        .take_while(|c| c.is_whitespace())
        .collect();

    match rule_id {
        "SOL-001" => {
            // Insert `/// CHECK:` safety comment directly above the unchecked account line.
            let insert_text =
                format!("{indent}/// CHECK: Verified owner and key constraints explicitly\n");
            doc.begin_undo_group();
            doc.replace_span(target_line, 0, 0, &insert_text);
            doc.end_undo_group();
            Some("Inserted `/// CHECK:` doc above AccountInfo (SOL-001) ✓".to_string())
        }
        "SOL-002" => {
            let replaced = if line_no_nl.contains("UncheckedAccount<'info>") {
                line_no_nl.replacen("UncheckedAccount<'info>", "Signer<'info>", 1)
            } else if line_no_nl.contains("AccountInfo<'info>") {
                line_no_nl.replacen("AccountInfo<'info>", "Signer<'info>", 1)
            } else {
                return None;
            };
            replace_entire_line(doc, target_line, &replaced);
            Some("Upgraded privileged account to `Signer<'info>` (SOL-002) ✓".to_string())
        }
        "SOL-005" => {
            let fixed = rewrite_simple_checked_math(line_no_nl)?;
            replace_entire_line(doc, target_line, &fixed);
            Some("Rewrote arithmetic using `checked_*` math (SOL-005) ✓".to_string())
        }
        "SOL-007" => {
            // Append `, bump` before closing `)]` of `#[account(seeds = [...])]`.
            let close_idx = line_no_nl.rfind(")]")?;
            let mut fixed = String::with_capacity(line_no_nl.len() + 6);
            fixed.push_str(&line_no_nl[..close_idx]);
            fixed.push_str(", bump");
            fixed.push_str(&line_no_nl[close_idx..]);
            replace_entire_line(doc, target_line, &fixed);
            Some("Added canonical `bump` constraint to PDA (SOL-007) ✓".to_string())
        }
        "SOL-015" => {
            let replaced = if line_no_nl.contains("println!(") {
                line_no_nl.replacen("println!(", "msg!(", 1)
            } else if line_no_nl.contains("print!(") {
                line_no_nl.replacen("print!(", "msg!(", 1)
            } else {
                return None;
            };
            replace_entire_line(doc, target_line, &replaced);
            Some("Replaced `print!`/`println!` with `msg!` (SOL-015) ✓".to_string())
        }
        "EVM-001" => {
            if !line_no_nl.contains("tx.origin") {
                return None;
            }
            let replaced = line_no_nl.replace("tx.origin", "msg.sender");
            replace_entire_line(doc, target_line, &replaced);
            Some("Replaced `tx.origin` with `msg.sender` (EVM-001) ✓".to_string())
        }
        "EVM-005" => {
            if !line_no_nl.contains('^') {
                return None;
            }
            let replaced = line_no_nl.replacen('^', "", 1);
            replace_entire_line(doc, target_line, &replaced);
            Some("Pinned Solidity pragma version (EVM-005) ✓".to_string())
        }
        "EVM-009" => {
            if !line_no_nl.contains("abi.encodePacked(") {
                return None;
            }
            let replaced = line_no_nl.replacen("abi.encodePacked(", "abi.encode(", 1);
            replace_entire_line(doc, target_line, &replaced);
            Some("Switched `abi.encodePacked` to `abi.encode` (EVM-009) ✓".to_string())
        }
        _ => None,
    }
}

/// Automatically reorders contiguous top-level Solidity state variable declarations inside the
/// contract containing `cursor_line` in descending slot-byte order to minimize 32-byte storage slots.
/// Wrapped in a single atomic Undo group so `Ctrl+Z` restores the original order cleanly.
pub fn auto_pack_solidity_storage(doc: &mut Document, cursor_line: usize) -> Option<String> {
    let lines: Vec<String> = (0..doc.line_count())
        .map(|i| {
            doc.rope
                .line(i)
                .to_string()
                .trim_end_matches(['\r', '\n'])
                .to_string()
        })
        .collect();

    // Locate the enclosing `contract ... {` line at or above `cursor_line`.
    let mut contract_line = None;
    for i in (0..=cursor_line.min(lines.len().saturating_sub(1))).rev() {
        let t = lines[i].trim();
        if (t.starts_with("contract ") || t.starts_with("abstract contract ")) && t.contains('{') {
            contract_line = Some(i);
            break;
        }
    }
    let start_c = contract_line?;

    // Collect top-level state variable declarations (`depth == 1`).
    let mut depth = 0i32;
    let mut var_lines: Vec<(usize, usize, String)> = Vec::new();
    for (idx, line) in lines.iter().enumerate().skip(start_c) {
        let t = line.trim();
        let prev_depth = depth;
        depth += t.matches('{').count() as i32;
        depth -= t.matches('}').count() as i32;
        if depth <= 0 && idx > start_c {
            break;
        }
        if prev_depth != 1 || depth != 1 {
            continue;
        }
        if t.is_empty()
            || t.starts_with("//")
            || t.starts_with("/*")
            || t.starts_with('*')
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
            var_lines.push((idx, sz, line.clone()));
        }
    }

    if var_lines.len() < 2 {
        return None;
    }

    // Check if descending sort actually reduces slot count.
    let before_slots = count_slots(var_lines.iter().map(|(_, s, _)| *s));
    let mut sorted = var_lines.clone();
    sorted.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let after_slots = count_slots(sorted.iter().map(|(_, s, _)| *s));
    if after_slots >= before_slots {
        return None;
    }

    // Rewrite each state variable's original line slot with the optimally sorted declaration in one atomic Undo step.
    let targets: Vec<(usize, String)> = var_lines
        .iter()
        .zip(sorted.iter())
        .map(|((orig_line, _, _), (_, _, new_text))| (*orig_line, new_text.clone()))
        .collect();

    doc.begin_undo_group();
    for (line_idx, new_text) in targets.into_iter().rev() {
        let len = doc.line_len(line_idx);
        doc.replace_span(line_idx, 0, len, &new_text);
    }
    doc.end_undo_group();

    let saved = before_slots - after_slots;
    Some(format!(
        "Auto-packed storage: {before_slots} → {after_slots} slots (saved ~{}k gas) ✓",
        saved * 20
    ))
}

fn replace_entire_line(doc: &mut Document, line: usize, replacement: &str) {
    let len = doc.line_len(line);
    doc.begin_undo_group();
    doc.replace_span(line, 0, len, replacement);
    doc.end_undo_group();
}

fn rewrite_simple_checked_math(line: &str) -> Option<String> {
    let (op, method) = if line.contains(" + ") {
        (" + ", "checked_add")
    } else if line.contains(" - ") {
        (" - ", "checked_sub")
    } else if line.contains(" * ") {
        (" * ", "checked_mul")
    } else {
        return None;
    };

    let (lhs_full, rhs_full) = line.split_once(op)?;
    let (prefix, lhs_expr) = match lhs_full.rsplit_once('=') {
        Some((p, e)) => (format!("{p}= "), e.trim()),
        None => (String::new(), lhs_full.trim()),
    };
    let has_semi = rhs_full.trim_end().ends_with(';');
    let rhs_expr = rhs_full.trim().trim_end_matches(';').trim();
    if lhs_expr.is_empty() || rhs_expr.is_empty() {
        return None;
    }
    let semi = if has_semi { ";" } else { "" };
    Some(format!(
        "{prefix}{lhs_expr}.{method}({rhs_expr}).ok_or(ErrorCode::MathOverflow)?{semi}"
    ))
}

fn count_slots(sizes: impl Iterator<Item = usize>) -> usize {
    let mut slots = 0usize;
    let mut used = 32usize;
    for sz in sizes {
        if used + sz > 32 {
            slots += 1;
            used = sz;
        } else {
            used += sz;
        }
    }
    slots
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quick_fixes_evm_and_solana_rules_and_auto_packs_storage() {
        let mut sol_doc = Document::new_untitled(1, 1);
        sol_doc.insert_str(
            "pragma solidity ^0.8.20;\ncontract Vault {\n    bool public paused;\n    uint256 public total;\n    address public owner;\n    function f() external { require(tx.origin == owner); }\n}\n",
        );

        assert!(apply_web3_quick_fix(&mut sol_doc, 0, "EVM-005").is_some());
        assert_eq!(
            sol_doc.rope.line(0).to_string().trim(),
            "pragma solidity 0.8.20;"
        );

        assert!(apply_web3_quick_fix(&mut sol_doc, 5, "EVM-001").is_some());
        assert!(sol_doc.rope.line(5).to_string().contains("msg.sender"));

        let pack_msg = auto_pack_solidity_storage(&mut sol_doc, 2);
        assert!(pack_msg.is_some());
        // uint256 (32) moved first, then address (20), then bool (1) -> 2 slots!
        assert!(sol_doc.rope.line(2).to_string().contains("uint256"));
        assert!(sol_doc.rope.line(3).to_string().contains("address"));
        assert!(sol_doc.rope.line(4).to_string().contains("bool"));
    }
}

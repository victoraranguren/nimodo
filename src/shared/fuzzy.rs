/// Result of a fuzzy match with relevance score and matched character indices.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuzzyMatch {
    pub score: i32,
    pub indices: Vec<usize>,
}

/// Performs a case-insensitive subsequence fuzzy match tuned for file paths and commands.
/// Rewards consecutive matches, word boundaries (`/`, `_`, `-`, `.`, space, camelCase),
/// and matches occurring inside the filename portion of a path.
pub fn fuzzy_match(query: &str, candidate: &str) -> Option<FuzzyMatch> {
    let query_trimmed = query.trim();
    if query_trimmed.is_empty() {
        return Some(FuzzyMatch {
            score: 0,
            indices: Vec::new(),
        });
    }

    let query_chars: Vec<char> = query_trimmed
        .chars()
        .flat_map(|c| c.to_lowercase())
        .collect();
    let cand_chars: Vec<char> = candidate.chars().collect();
    let cand_lower: Vec<char> = cand_chars
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();

    if query_chars.len() > cand_lower.len() {
        return None;
    }

    let filename_start = cand_chars
        .iter()
        .rposition(|&c| c == '/' || c == '\\')
        .map_or(0, |pos| pos + 1);

    // Greedy forward pass with lookahead preference for word boundaries.
    let mut indices = Vec::with_capacity(query_chars.len());
    let mut search_from = 0usize;

    for &qc in &query_chars {
        let mut best_pos: Option<usize> = None;
        let mut best_local = i32::MIN;

        for (idx, &cc) in cand_lower.iter().enumerate().skip(search_from) {
            if cc == qc {
                let mut local = 0i32;
                if idx == 0 || is_boundary(&cand_chars, idx) {
                    local += 18;
                }
                if idx >= filename_start {
                    local += 12;
                }
                if let Some(&prev) = indices.last() {
                    if idx == prev + 1 {
                        local += 25;
                    }
                } else if idx == 0 {
                    local += 20;
                }
                // Favor earlier matches when local bonuses tie.
                local -= (idx as i32) / 4;

                if local > best_local {
                    best_local = local;
                    best_pos = Some(idx);
                    // Short-circuit on an immediate consecutive match.
                    if let Some(&prev) = indices.last()
                        && idx == prev + 1
                    {
                        break;
                    }
                }
            }
        }

        let pos = best_pos?;
        indices.push(pos);
        search_from = pos + 1;
    }

    // Score the matched indices.
    let mut score = 0i32;
    let mut consecutive = 0i32;
    for (i, &pos) in indices.iter().enumerate() {
        score += 10;
        if pos == 0 || is_boundary(&cand_chars, pos) {
            score += 20;
        }
        if pos >= filename_start {
            score += 14;
        }
        if i > 0 {
            let prev = indices[i - 1];
            if pos == prev + 1 {
                consecutive += 1;
                score += 18 + consecutive * 6;
            } else {
                consecutive = 0;
                let gap = (pos - prev - 1) as i32;
                score -= gap.min(12);
            }
        } else if pos == 0 || pos == filename_start {
            score += 24;
        }
    }

    // Prefer shorter candidates when everything else is equal.
    score -= (cand_chars.len() as i32) / 3;

    Some(FuzzyMatch { score, indices })
}

fn is_boundary(chars: &[char], idx: usize) -> bool {
    if idx == 0 {
        return true;
    }
    let prev = chars[idx - 1];
    let curr = chars[idx];
    matches!(prev, '/' | '\\' | '_' | '-' | '.' | ' ' | ':')
        || (prev.is_lowercase() && curr.is_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_and_ranks_filename_higher_than_scattered_path() {
        let m1 = fuzzy_match("buf", "src/features/editor/buffer.rs");
        let m2 = fuzzy_match("buf", "src/b_util/other/file.rs");
        assert!(m1.is_some());
        assert!(m2.is_some());
        let s1 = m1.map(|m| m.score).unwrap_or(i32::MIN);
        let s2 = m2.map(|m| m.score).unwrap_or(i32::MIN);
        assert!(s1 > s2, "expected {s1} > {s2}");
    }

    #[test]
    fn empty_query_matches_everything() {
        let m = fuzzy_match("", "Cargo.toml");
        assert_eq!(
            m,
            Some(FuzzyMatch {
                score: 0,
                indices: Vec::new()
            })
        );
    }

    #[test]
    fn non_matching_returns_none() {
        assert!(fuzzy_match("xyz", "src/main.rs").is_none());
    }
}

//! Fuzzy matching for commit search — the same rules as the frontend's
//! `src/lib/util/fuzzy.ts`: a query's letters appear in order with gaps
//! allowed; spaces split it into words that each match on their own; a plain
//! substring ranks highest, then runs of letters and word starts.

const SEPARATORS: &[char] = &['/', '\\', '-', '_', '.', ' ', ':', '@', '(', '['];

fn is_word_start(chars: &[char], i: usize) -> bool {
    if i == 0 {
        return true;
    }
    let prev = chars[i - 1];
    if SEPARATORS.contains(&prev) {
        return true;
    }
    chars[i].is_uppercase() && prev.is_lowercase()
}

fn word_score(chars: &[char], lower: &[char], lower_str: &str, word: &str) -> Option<f64> {
    if let Some(byte_at) = lower_str.find(word) {
        let at = lower_str[..byte_at].chars().count();
        let start_bonus = if is_word_start(chars, at) { 200.0 } else { 0.0 };
        return Some(
            1000.0 + word.chars().count() as f64 * 10.0 + start_bonus - at.min(100) as f64,
        );
    }
    let mut score = 0.0;
    let mut ti = 0usize;
    let mut prev: Option<usize> = None;
    for ch in word.chars() {
        let mut found = None;
        for (j, &c) in lower.iter().enumerate().skip(ti) {
            if c != ch {
                continue;
            }
            if found.is_none() {
                found = Some(j);
            }
            if prev.map(|p| j == p + 1).unwrap_or(false) || is_word_start(chars, j) {
                found = Some(j);
                break;
            }
        }
        let f = found?;
        score += 1.0;
        if prev.map(|p| f == p + 1).unwrap_or(false) {
            score += 8.0;
        }
        if is_word_start(chars, f) {
            score += 10.0;
        }
        score -= (f - ti).min(10) as f64 * 0.5;
        prev = Some(f);
        ti = f + 1;
    }
    Some(score)
}

/// How well `query` fuzzy-matches `text` (higher is better), or None.
pub fn score(text: &str, query: &str) -> Option<f64> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if words.is_empty() {
        return Some(0.0);
    }
    // Lowercase per char so indices line up with `chars`.
    let chars: Vec<char> = text.chars().collect();
    let lower: Vec<char> = chars
        .iter()
        .map(|c| c.to_lowercase().next().unwrap_or(*c))
        .collect();
    let lower_str: String = lower.iter().collect();
    let mut total = 0.0;
    for w in &words {
        total += word_score(&chars, &lower, &lower_str, w)?;
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_in_order_with_gaps_and_ranks_substrings_first() {
        assert!(score("Validate postcode format", "vpf").is_some());
        assert!(score("Validate postcode format", "fpv").is_none());
        assert!(
            score("Validate postcode", "postcode").unwrap()
                > score("Validate postcode", "vpc").unwrap()
        );
        assert!(score("Fix the login page", "page fix").is_some());
    }
}

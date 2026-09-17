//! Shannon-entropy heuristics for detecting high-entropy secret-like strings.

/// Shannon entropy (bits per character) of a string.
pub fn shannon_entropy(s: &str) -> f64 {
    if s.is_empty() {
        return 0.0;
    }
    let mut counts = [0usize; 256];
    let mut total = 0usize;
    for b in s.bytes() {
        counts[b as usize] += 1;
        total += 1;
    }
    let total_f = total as f64;
    let mut entropy = 0.0;
    for &c in counts.iter() {
        if c > 0 {
            let p = c as f64 / total_f;
            entropy -= p * p.log2();
        }
    }
    entropy
}

/// Character class of a candidate token, used to pick an entropy threshold.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Charset {
    Hex,
    Base64,
    Other,
}

/// Classify a token's character set (all-hex, base64-ish, or other).
pub fn classify(s: &str) -> Charset {
    if !s.is_empty() && s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Charset::Hex;
    }
    let base64ish = s.bytes().all(|b| {
        b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'-' || b == b'_' || b == b'='
    });
    if base64ish {
        Charset::Base64
    } else {
        Charset::Other
    }
}

/// Whether a token looks like a high-entropy secret: long enough and above the
/// entropy threshold for its character class.
pub fn is_high_entropy(token: &str) -> bool {
    let len = token.chars().count();
    if len < 20 {
        return false;
    }
    let e = shannon_entropy(token);
    match classify(token) {
        // Hex uses only 16 symbols, so max entropy is 4.0; random hex ≈ 4.0.
        Charset::Hex => e >= 3.0 && len >= 32,
        // Base64/base62 secrets typically exceed 4.5 bits/char.
        Charset::Base64 => e >= 4.0,
        Charset::Other => e >= 4.2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_and_uniform() {
        assert_eq!(shannon_entropy(""), 0.0);
        assert_eq!(shannon_entropy("aaaa"), 0.0);
    }

    #[test]
    fn entropy_increases_with_variety() {
        let low = shannon_entropy("aaaabbbb");
        let high = shannon_entropy("abcdefgh");
        assert!(high > low);
    }

    #[test]
    fn classifies_charsets() {
        assert_eq!(classify("deadbeef1234"), Charset::Hex);
        assert_eq!(classify("AKIA_test-123"), Charset::Base64);
        assert_eq!(classify("hello world!"), Charset::Other);
    }

    #[test]
    fn random_base64_is_high_entropy() {
        // A realistic 40-char random-ish secret.
        assert!(is_high_entropy("wJalrXUtnFEMIK7MDENGbPxRfiCYEXAMPLEKEY"));
    }

    #[test]
    fn english_words_are_not_high_entropy() {
        assert!(!is_high_entropy("this_is_a_normal_variable_name_here"));
    }

    #[test]
    fn short_strings_are_never_high_entropy() {
        assert!(!is_high_entropy("abc123"));
    }

    #[test]
    fn long_hex_hash_is_high_entropy() {
        assert!(is_high_entropy(
            "5f4dcc3b5aa765d61d8327deb882cf99abcd1234ef567890"
        ));
    }
}

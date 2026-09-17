//! The secret scanner: runs the rule engine + entropy heuristic over the added
//! lines of a staged diff, producing findings for the commit UI.

use std::collections::HashSet;

use git2::Repository;
use serde::Serialize;

use super::entropy::is_high_entropy;
use super::rules::{all_rules, Confidence};
use crate::error::CommitmentError;
use crate::git::diff::staged_diffs;

/// Rule id for the entropy heuristic (not a regex rule).
pub const ENTROPY_RULE_ID: &str = "high-entropy";

/// A detected potential secret.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SecretFinding {
    pub rule_id: String,
    pub rule_name: String,
    pub confidence: Confidence,
    pub file: String,
    /// 1-based line number in the new file.
    pub line: u32,
    /// The matched text, masked so the secret itself is not echoed in full.
    pub snippet: String,
}

/// Mask a secret so it is recognisable but not fully exposed: keep the first 4
/// and last 2 characters, replace the middle with bullets.
pub fn mask(secret: &str) -> String {
    let chars: Vec<char> = secret.chars().collect();
    let n = chars.len();
    if n <= 8 {
        return "•".repeat(n.max(1));
    }
    let head: String = chars[..4].iter().collect();
    let tail: String = chars[n - 2..].iter().collect();
    format!("{head}{}{tail}", "•".repeat(n - 6))
}

/// Split a line into candidate high-entropy tokens.
fn tokens(line: &str) -> Vec<&str> {
    line.split(|c: char| {
        !(c.is_ascii_alphanumeric() || c == '+' || c == '/' || c == '=' || c == '_' || c == '-')
    })
    .filter(|t| !t.is_empty())
    .collect()
}

/// Scan a set of `(line_number, content)` pairs for a single file. `disabled`
/// holds rule ids to skip. Exposed for unit testing without a repository.
pub fn scan_lines(
    file: &str,
    lines: &[(u32, String)],
    disabled: &HashSet<String>,
) -> Vec<SecretFinding> {
    let mut findings = Vec::new();

    for (lineno, content) in lines {
        // Track spans already flagged by a regex rule so the entropy heuristic
        // does not double-report them.
        let mut matched_spans: Vec<(usize, usize)> = Vec::new();

        for rule in all_rules() {
            if disabled.contains(rule.id) {
                continue;
            }
            for m in rule.regex.find_iter(content) {
                matched_spans.push((m.start(), m.end()));
                findings.push(SecretFinding {
                    rule_id: rule.id.to_string(),
                    rule_name: rule.name.to_string(),
                    confidence: rule.confidence,
                    file: file.to_string(),
                    line: *lineno,
                    snippet: mask(m.as_str()),
                });
            }
        }

        if !disabled.contains(ENTROPY_RULE_ID) {
            for token in tokens(content) {
                if !is_high_entropy(token) {
                    continue;
                }
                // Skip if this token sits inside an already-matched span.
                if let Some(pos) = content.find(token) {
                    let end = pos + token.len();
                    if matched_spans.iter().any(|(s, e)| pos >= *s && end <= *e) {
                        continue;
                    }
                }
                findings.push(SecretFinding {
                    rule_id: ENTROPY_RULE_ID.to_string(),
                    rule_name: "High-entropy string".to_string(),
                    confidence: Confidence::Low,
                    file: file.to_string(),
                    line: *lineno,
                    snippet: mask(token),
                });
            }
        }
    }

    findings
}

/// Scan the added lines of the staged diff for likely secrets.
pub fn scan_staged(
    repo: &Repository,
    disabled: &HashSet<String>,
) -> Result<Vec<SecretFinding>, CommitmentError> {
    let diffs = staged_diffs(repo)?;
    let mut findings = Vec::new();
    for fd in diffs {
        if fd.binary {
            continue;
        }
        let mut lines: Vec<(u32, String)> = Vec::new();
        for hunk in &fd.hunks {
            for line in &hunk.lines {
                if line.kind == crate::git::dto::DiffLineKind::Addition {
                    let lineno = line.new_lineno.unwrap_or(0);
                    lines.push((lineno, line.content.trim_end_matches('\n').to_string()));
                }
            }
        }
        findings.extend(scan_lines(&fd.path, &lines, disabled));
    }
    Ok(findings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::stage::stage_file;
    use crate::git::test_support::{commit_file, init_repo, write_file};

    fn no_disabled() -> HashSet<String> {
        HashSet::new()
    }

    #[test]
    fn mask_hides_the_middle() {
        assert_eq!(mask("AKIAIOSFODNN7EXAMPLE"), "AKIA••••••••••••••LE");
        assert_eq!(mask("short"), "•••••");
    }

    #[test]
    fn scan_lines_detects_aws_key() {
        let lines = vec![(3, "const key = 'AKIAIOSFODNN7EXAMPLE';".to_string())];
        let findings = scan_lines("config.js", &lines, &no_disabled());
        assert!(findings.iter().any(|f| f.rule_id == "aws-access-key-id"));
        let f = findings
            .iter()
            .find(|f| f.rule_id == "aws-access-key-id")
            .unwrap();
        assert_eq!(f.line, 3);
        assert!(!f.snippet.contains("IOSFODNN"));
    }

    #[test]
    fn scan_lines_respects_disabled_rules() {
        let lines = vec![(1, "AKIAIOSFODNN7EXAMPLE".to_string())];
        let mut disabled = HashSet::new();
        disabled.insert("aws-access-key-id".to_string());
        disabled.insert(ENTROPY_RULE_ID.to_string());
        let findings = scan_lines("f", &lines, &disabled);
        assert!(findings.is_empty());
    }

    #[test]
    fn entropy_does_not_double_report_regex_match() {
        let tok = format!("ghp_{}", "abcd1234abcd1234abcd1234abcd1234abcd");
        let lines = vec![(1, format!("token = \"{tok}\""))];
        let findings = scan_lines("f", &lines, &no_disabled());
        // Only the github-token rule should fire, not entropy for the same span.
        let entropy_hits = findings
            .iter()
            .filter(|f| f.rule_id == ENTROPY_RULE_ID)
            .count();
        assert_eq!(entropy_hits, 0);
        assert!(findings.iter().any(|f| f.rule_id == "github-token"));
    }

    #[test]
    fn clean_code_has_no_findings() {
        let lines = vec![
            (1, "fn main() {".to_string()),
            (2, "    println!(\"hello world\");".to_string()),
            (3, "}".to_string()),
        ];
        assert!(scan_lines("main.rs", &lines, &no_disabled()).is_empty());
    }

    #[test]
    fn scan_staged_finds_secret_in_index() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "seed", "x", "seed");
        write_file(
            repo.workdir().unwrap(),
            "creds.env",
            "AWS_KEY=AKIAIOSFODNN7EXAMPLE\n",
        );
        stage_file(&repo, "creds.env").unwrap();

        let findings = scan_staged(&repo, &no_disabled()).unwrap();
        assert!(findings.iter().any(|f| f.rule_id == "aws-access-key-id"));
        assert_eq!(findings[0].file, "creds.env");
    }

    #[test]
    fn scan_staged_ignores_unstaged_changes() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "seed", "x", "seed");
        // Written but NOT staged.
        write_file(
            repo.workdir().unwrap(),
            "creds.env",
            "AWS_KEY=AKIAIOSFODNN7EXAMPLE\n",
        );
        let findings = scan_staged(&repo, &no_disabled()).unwrap();
        assert!(findings.is_empty());
    }
}

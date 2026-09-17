//! Built-in secret-detection rules (regex-based), plus the rule metadata the
//! settings UI toggles.

use std::sync::OnceLock;

use regex::Regex;
use serde::Serialize;

/// Confidence that a match is a real secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Confidence {
    High,
    Medium,
    Low,
}

/// A compiled detection rule.
pub struct Rule {
    pub id: &'static str,
    pub name: &'static str,
    pub confidence: Confidence,
    pub regex: Regex,
}

/// Serialisable rule metadata for the settings UI (no compiled regex).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleInfo {
    pub id: String,
    pub name: String,
    pub confidence: Confidence,
}

struct RawRule {
    id: &'static str,
    name: &'static str,
    confidence: Confidence,
    pattern: &'static str,
}

/// The raw rule definitions. Patterns are gitleaks-inspired.
fn raw_rules() -> &'static [RawRule] {
    &[
        RawRule {
            id: "aws-access-key-id",
            name: "AWS Access Key ID",
            confidence: Confidence::High,
            pattern: r"\b(A3T[A-Z0-9]|AKIA|AGPA|AIDA|AROA|AIPA|ANPA|ANVA|ASIA)[A-Z0-9]{16}\b",
        },
        RawRule {
            id: "private-key",
            name: "Private Key Block",
            confidence: Confidence::High,
            pattern: r"-----BEGIN (?:RSA |EC |DSA |OPENSSH |PGP )?PRIVATE KEY-----",
        },
        RawRule {
            id: "github-token",
            name: "GitHub Token",
            confidence: Confidence::High,
            pattern: r"\b(?:ghp|gho|ghu|ghs|ghr)_[A-Za-z0-9]{36}\b",
        },
        RawRule {
            id: "github-pat",
            name: "GitHub Fine-grained PAT",
            confidence: Confidence::High,
            pattern: r"\bgithub_pat_[A-Za-z0-9_]{22,}\b",
        },
        RawRule {
            id: "gitlab-pat",
            name: "GitLab Personal Access Token",
            confidence: Confidence::High,
            pattern: r"\bglpat-[A-Za-z0-9_\-]{20}\b",
        },
        RawRule {
            id: "slack-token",
            name: "Slack Token",
            confidence: Confidence::High,
            pattern: r"\bxox[baprs]-[A-Za-z0-9-]{10,}\b",
        },
        RawRule {
            id: "google-api-key",
            name: "Google API Key",
            confidence: Confidence::High,
            pattern: r"\bAIza[0-9A-Za-z\-_]{35}\b",
        },
        RawRule {
            id: "stripe-secret-key",
            name: "Stripe Secret Key",
            confidence: Confidence::High,
            pattern: r"\bsk_live_[0-9a-zA-Z]{24}\b",
        },
        RawRule {
            id: "slack-webhook",
            name: "Slack Webhook URL",
            confidence: Confidence::High,
            pattern: r"https://hooks\.slack\.com/services/[A-Za-z0-9/]+",
        },
        RawRule {
            id: "jwt",
            name: "JSON Web Token",
            confidence: Confidence::Medium,
            pattern: r"\beyJ[A-Za-z0-9_\-]{10,}\.eyJ[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-]{10,}\b",
        },
        RawRule {
            id: "generic-assignment",
            name: "Generic Secret Assignment",
            confidence: Confidence::Medium,
            pattern: r#"(?i)(?:api[_-]?key|secret|token|passwd|password|access[_-]?key)['"]?\s*[:=]\s*['"][0-9A-Za-z\-_/+=.]{12,}['"]"#,
        },
    ]
}

/// Compile all rules once.
pub fn all_rules() -> &'static [Rule] {
    static RULES: OnceLock<Vec<Rule>> = OnceLock::new();
    RULES.get_or_init(|| {
        raw_rules()
            .iter()
            .map(|r| Rule {
                id: r.id,
                name: r.name,
                confidence: r.confidence,
                // Patterns are compile-time constants and known-valid.
                regex: Regex::new(r.pattern).expect("valid secret rule regex"),
            })
            .collect()
    })
}

/// Rule metadata for the settings UI.
pub fn rule_infos() -> Vec<RuleInfo> {
    all_rules()
        .iter()
        .map(|r| RuleInfo {
            id: r.id.to_string(),
            name: r.name.to_string(),
            confidence: r.confidence,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(id: &str) -> &'static Rule {
        all_rules().iter().find(|r| r.id == id).unwrap()
    }

    #[test]
    fn all_rules_compile() {
        assert!(all_rules().len() >= 10);
    }

    #[test]
    fn aws_key_matches() {
        assert!(rule("aws-access-key-id")
            .regex
            .is_match("AKIAIOSFODNN7EXAMPLE"));
        assert!(!rule("aws-access-key-id").regex.is_match("not a key"));
    }

    #[test]
    fn github_token_matches() {
        let tok = format!("ghp_{}", "a".repeat(36));
        assert!(rule("github-token").regex.is_match(&tok));
    }

    #[test]
    fn private_key_matches() {
        assert!(rule("private-key")
            .regex
            .is_match("-----BEGIN OPENSSH PRIVATE KEY-----"));
        assert!(rule("private-key")
            .regex
            .is_match("-----BEGIN PRIVATE KEY-----"));
    }

    #[test]
    fn generic_assignment_matches_quoted_secret() {
        assert!(rule("generic-assignment")
            .regex
            .is_match(r#"api_key = "abcd1234efgh5678""#));
        // A short value is not matched.
        assert!(!rule("generic-assignment").regex.is_match(r#"key = "x""#));
    }

    #[test]
    fn rule_infos_have_no_regex() {
        let infos = rule_infos();
        assert_eq!(infos.len(), all_rules().len());
    }
}

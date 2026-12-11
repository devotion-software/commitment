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
            // PKCS#8 encrypted keys and PGP's "… PRIVATE KEY BLOCK" too.
            pattern: r"-----BEGIN (?:RSA |EC |DSA |OPENSSH |PGP |ENCRYPTED )?PRIVATE KEY(?: BLOCK)?-----",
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
            // 20 characters in older tokens; newer ones are longer and dotted.
            pattern: r"\bglpat-[A-Za-z0-9_\-.]{20,}",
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
            // Secret and restricted keys; current ones run to ~100 characters.
            pattern: r"\b[sr]k_live_[0-9a-zA-Z]{24,}",
        },
        RawRule {
            id: "anthropic-api-key",
            name: "Anthropic API Key",
            confidence: Confidence::High,
            pattern: r"\bsk-ant-[A-Za-z0-9_\-]{32,}",
        },
        RawRule {
            id: "openai-api-key",
            name: "OpenAI API Key",
            confidence: Confidence::High,
            // Legacy, project, service-account and admin keys all carry
            // "T3BlbkFJ" ("OpenAI" in base64) mid-key.
            pattern: r"\bsk-(?:proj-|svcacct-|admin-)?[A-Za-z0-9_\-]{16,}T3BlbkFJ[A-Za-z0-9_\-]{16,}",
        },
        RawRule {
            id: "npm-token",
            name: "npm Access Token",
            confidence: Confidence::High,
            pattern: r"\bnpm_[A-Za-z0-9]{36}\b",
        },
        RawRule {
            id: "aws-secret-access-key",
            name: "AWS Secret Access Key",
            confidence: Confidence::High,
            // 40 characters of base64 with nothing to mark it out, so only
            // where it's named.
            pattern: r#"(?i)aws_?secret_?(?:access_?)?key['"]?\s*[:=]\s*['"]?[A-Za-z0-9/+]{40}"#,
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
    fn current_token_formats_match() {
        let m = |id: &str, text: &str| rule(id).regex.is_match(text);
        // Stripe keys longer than 24 characters, restricted ones too.
        assert!(m(
            "stripe-secret-key",
            &format!("sk_live_{}", "a1B2".repeat(24))
        ));
        assert!(m(
            "stripe-secret-key",
            &format!("rk_live_{}", "x".repeat(24))
        ));
        assert!(!m(
            "stripe-secret-key",
            &format!("sk_test_{}", "abcdef".repeat(4))
        ));
        // Newer GitLab tokens.
        assert!(m("gitlab-pat", &format!("glpat-{}", "a".repeat(20))));
        assert!(m(
            "gitlab-pat",
            "glpat-AbCdEfGhIjKlMnOpQrStUvWxYz.01.1a2b3c4d5"
        ));
        assert!(!m("gitlab-pat", "glpat-short"));
        assert!(m("private-key", "-----BEGIN ENCRYPTED PRIVATE KEY-----"));
        assert!(m("private-key", "-----BEGIN PGP PRIVATE KEY BLOCK-----"));
        assert!(!m("private-key", "-----BEGIN PUBLIC KEY-----"));
        assert!(m(
            "anthropic-api-key",
            &format!("sk-ant-api03-{}", "Ab9_-".repeat(19))
        ));
        let openai = format!("{}T3BlbkFJ{}", "A1b2".repeat(5), "C3d4".repeat(5));
        assert!(m("openai-api-key", &format!("sk-{openai}")));
        assert!(m("openai-api-key", &format!("sk-proj-{openai}")));
        assert!(!m("openai-api-key", &format!("sk-{}", "a".repeat(48))));
        assert!(!m(
            "openai-api-key",
            &format!("sk-ant-api03-{}", "a".repeat(90))
        ));
        assert!(m("npm-token", &format!("npm_{}", "a1".repeat(18))));
        assert!(m(
            "aws-secret-access-key",
            "aws_secret_access_key = wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY"
        ));
        assert!(m(
            "aws-secret-access-key",
            r#""AWS_SECRET_KEY": "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY""#
        ));
        assert!(!m("aws-secret-access-key", "aws_secret_access_key = short"));
    }

    #[test]
    fn rule_infos_have_no_regex() {
        let infos = rule_infos();
        assert_eq!(infos.len(), all_rules().len());
    }
}

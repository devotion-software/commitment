//! Secret detection: a rule + entropy engine run against staged hunks before a
//! commit, surfacing likely credentials as non-blocking, confirm-to-proceed
//! warnings in the commit UI (plan §16).

pub mod entropy;
pub mod rules;
pub mod scanner;

use rules::{rule_infos, RuleInfo};
use scanner::ENTROPY_RULE_ID;

/// All toggleable rules, including the entropy heuristic, for the settings UI.
pub fn all_rule_infos() -> Vec<RuleInfo> {
    let mut infos = rule_infos();
    infos.push(RuleInfo {
        id: ENTROPY_RULE_ID.to_string(),
        name: "High-entropy string".to_string(),
        confidence: rules::Confidence::Low,
    });
    infos
}

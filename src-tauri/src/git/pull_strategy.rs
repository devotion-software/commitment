//! How a pull combines diverged changes: merge, rebase, or refuse (fast-forward
//! only). Read from git's own settings, as `git pull` does —
//! `branch.<name>.rebase`, then `pull.rebase`, with `pull.ff = only` — so the
//! app and the command line agree; and set by writing those same keys.

use git2::{Config, ConfigLevel, Repository};
use serde::{Deserialize, Serialize};

use crate::error::CommitmentError;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PullStrategy {
    /// A merge commit joins them (git's default).
    Merge,
    /// Your commits are replayed on top of the remote's.
    Rebase,
    /// Only fast-forwards: diverged changes are left for you to combine.
    FastForwardOnly,
}

/// The strategy a pull uses here, and what each level sets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PullSettings {
    /// What a pull of the current branch does.
    pub effective: PullStrategy,
    /// Set in this repository's config, if at all.
    pub repo: Option<PullStrategy>,
    /// Set in your global git config, if at all.
    pub global: Option<PullStrategy>,
}

/// Where a setting is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Level {
    Repo,
    Global,
}

/// git's reading of a `rebase` value: true, interactive or merges rebase.
fn rebases(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" | "interactive" | "i" | "merges" | "m" | "preserve" | "p" => {
            Some(true)
        }
        "false" | "no" | "off" | "0" | "" => Some(false),
        _ => None,
    }
}

/// What `config` says, if it says anything: `branch` first, then `pull.*`.
fn read(config: &Config, branch: Option<&str>) -> Option<PullStrategy> {
    let rebase = branch
        .and_then(|b| config.get_string(&format!("branch.{b}.rebase")).ok())
        .or_else(|| config.get_string("pull.rebase").ok())
        .and_then(|v| rebases(&v));
    let ff_only = config
        .get_string("pull.ff")
        .map(|v| v.trim().eq_ignore_ascii_case("only"))
        .unwrap_or(false);
    match (rebase, ff_only) {
        (Some(true), _) => Some(PullStrategy::Rebase),
        (_, true) => Some(PullStrategy::FastForwardOnly),
        (Some(false), false) => Some(PullStrategy::Merge),
        (None, false) => None,
    }
}

fn current_branch(repo: &Repository) -> Option<String> {
    let head = repo.head().ok()?;
    head.is_branch()
        .then(|| head.shorthand().map(str::to_string))
        .flatten()
}

/// The strategy a pull of the current branch uses (all config levels).
pub fn effective(repo: &Repository) -> PullStrategy {
    repo.config()
        .ok()
        .and_then(|c| read(&c, current_branch(repo).as_deref()))
        .unwrap_or(PullStrategy::Merge)
}

/// The global git config file, made if there isn't one yet (as `git config
/// --global` does).
fn global_config() -> Result<Config, CommitmentError> {
    if let Ok(path) = Config::find_global() {
        return Ok(Config::open(&path)?);
    }
    let home = dirs::home_dir()
        .ok_or_else(|| CommitmentError::Refused("Couldn't find your home folder.".into()))?;
    Ok(Config::open(&home.join(".gitconfig"))?)
}

pub fn settings(repo: &Repository) -> Result<PullSettings, CommitmentError> {
    let local = repo.config()?.open_level(ConfigLevel::Local).ok();
    let global = Config::find_global()
        .ok()
        .and_then(|p| Config::open(&p).ok());
    Ok(PullSettings {
        effective: effective(repo),
        repo: local.as_ref().and_then(|c| read(c, None)),
        global: global.as_ref().and_then(|c| read(c, None)),
    })
}

fn remove(config: &mut Config, key: &str) -> Result<(), CommitmentError> {
    match config.remove(key) {
        Err(e) if e.code() != git2::ErrorCode::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// Write `strategy` to `level` (None clears it there, so the level below —
/// or git's default, merge — applies).
fn write(config: &mut Config, strategy: Option<PullStrategy>) -> Result<(), CommitmentError> {
    match strategy {
        None => {
            remove(config, "pull.rebase")?;
            remove(config, "pull.ff")?;
        }
        Some(PullStrategy::Merge) => {
            config.set_str("pull.rebase", "false")?;
            remove(config, "pull.ff")?;
        }
        Some(PullStrategy::Rebase) => {
            config.set_str("pull.rebase", "true")?;
            remove(config, "pull.ff")?;
        }
        Some(PullStrategy::FastForwardOnly) => {
            config.set_str("pull.rebase", "false")?;
            config.set_str("pull.ff", "only")?;
        }
    }
    Ok(())
}

pub fn set(
    repo: &Repository,
    level: Level,
    strategy: Option<PullStrategy>,
) -> Result<PullSettings, CommitmentError> {
    match level {
        Level::Repo => write(
            &mut repo.config()?.open_level(ConfigLevel::Local)?,
            strategy,
        )?,
        Level::Global => write(&mut global_config()?, strategy)?,
    }
    settings(repo)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::test_support::{commit_file, init_repo};

    fn local(repo: &Repository) -> Config {
        repo.config()
            .unwrap()
            .open_level(ConfigLevel::Local)
            .unwrap()
    }

    #[test]
    fn reads_git_settings_as_git_pull_does() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        commit_file(&repo, "a.txt", "a\n", "first");
        let branch = current_branch(&repo).unwrap();
        let mut cfg = local(&repo);

        assert_eq!(read(&cfg, None), None);
        cfg.set_str("pull.rebase", "true").unwrap();
        assert_eq!(read(&cfg, None), Some(PullStrategy::Rebase));
        cfg.set_str("pull.rebase", "merges").unwrap();
        assert_eq!(read(&cfg, None), Some(PullStrategy::Rebase));
        cfg.set_str("pull.rebase", "false").unwrap();
        assert_eq!(read(&cfg, None), Some(PullStrategy::Merge));
        cfg.set_str("pull.ff", "only").unwrap();
        assert_eq!(read(&cfg, None), Some(PullStrategy::FastForwardOnly));
        // A branch's own setting wins over pull.rebase.
        cfg.set_str(&format!("branch.{branch}.rebase"), "true")
            .unwrap();
        assert_eq!(effective(&repo), PullStrategy::Rebase);
    }

    #[test]
    fn writes_the_same_keys_and_clears_them() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        let s = set(&repo, Level::Repo, Some(PullStrategy::FastForwardOnly)).unwrap();
        assert_eq!(s.repo, Some(PullStrategy::FastForwardOnly));
        assert_eq!(local(&repo).get_string("pull.ff").unwrap(), "only");
        let s = set(&repo, Level::Repo, Some(PullStrategy::Rebase)).unwrap();
        assert_eq!(s.repo, Some(PullStrategy::Rebase));
        assert!(local(&repo).get_string("pull.ff").is_err());
        let s = set(&repo, Level::Repo, None).unwrap();
        assert_eq!(s.repo, None);
        assert!(local(&repo).get_string("pull.rebase").is_err());
        // Clearing what isn't there is fine.
        set(&repo, Level::Repo, None).unwrap();
    }
}

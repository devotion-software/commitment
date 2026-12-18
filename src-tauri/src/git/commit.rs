//! Commit creation and amend.

use git2::{Repository, Signature};

use super::dto::{CommitInfo, Contributor, Person};
use crate::error::CommitmentError;

/// An explicit author/committer identity chosen for a commit (e.g. from a
/// linked account), overriding the repo's `user.name` / `user.email`.
pub struct Identity<'a> {
    pub name: &'a str,
    pub email: &'a str,
}

/// Resolve the committer/author signature. When an explicit `identity` is given
/// (the user picked an account to commit as) it wins; otherwise the repo's
/// `user.name` / `user.email`.
fn signature(
    repo: &Repository,
    identity: Option<&Identity>,
) -> Result<Signature<'static>, CommitmentError> {
    if let Some(id) = identity {
        return Ok(Signature::now(id.name, id.email)?);
    }
    user_signature(repo)
}

/// You, from git config, for every commit the app makes (merges, picks,
/// reverts, rebases…). With no `user.name` / `user.email` this refuses
/// rather than make commits by a made-up "Commitment <commitment@localhost>"
/// that would end up pushed under nobody's name.
pub fn user_signature(repo: &Repository) -> Result<Signature<'static>, CommitmentError> {
    match repo.signature() {
        Ok(sig) => Ok(sig.to_owned()),
        Err(_) => Err(CommitmentError::IdentityRequired),
    }
}

/// You from git config, or "Commitment" when git doesn't know you: only for
/// what never leaves this computer (stashes), never for commits.
pub fn local_signature(repo: &Repository) -> Result<Signature<'static>, CommitmentError> {
    match repo.signature() {
        Ok(sig) => Ok(sig.to_owned()),
        Err(_) => Ok(Signature::now("Commitment", "commitment@localhost")?),
    }
}

/// Save `name` and `email` as `user.name` / `user.email`: in the user's
/// global git config (`~/.gitconfig`), or in this repository's only.
pub fn set_git_identity(
    repo: &Repository,
    name: &str,
    email: &str,
    global: bool,
) -> Result<(), CommitmentError> {
    let (name, email) = (name.trim(), email.trim());
    if name.is_empty() || email.is_empty() || name.contains('\n') || email.contains('\n') {
        return Err(CommitmentError::Refused(
            "Enter both a name and an email.".into(),
        ));
    }
    let mut config = if global {
        git2::Config::open_default()?.open_global()?
    } else {
        repo.config()?.open_level(git2::ConfigLevel::Local)?
    };
    config.set_str("user.name", name)?;
    config.set_str("user.email", email)?;
    Ok(())
}

/// The repo's git-config identity (`user.name` / `user.email`), if set — who
/// a commit is authored as when no account is chosen.
pub fn git_identity(repo: &Repository) -> Option<Person> {
    let sig = repo.signature().ok()?;
    Some(Person {
        name: sig.name()?.to_string(),
        email: sig.email()?.to_string(),
    })
}

/// People who authored the last `scan` commits on HEAD, most commits first
/// (for `Co-authored-by:` trailers). Grouped by email.
pub fn contributors(repo: &Repository, scan: usize) -> Result<Vec<Contributor>, CommitmentError> {
    let mut walk = repo.revwalk()?;
    match repo.head() {
        Ok(head) => walk.push(head.peel_to_commit()?.id())?,
        Err(e) if e.code() == git2::ErrorCode::UnbornBranch => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    }
    let mut by_email: Vec<Contributor> = Vec::new();
    for oid in walk.take(scan) {
        let commit = repo.find_commit(oid?)?;
        let author = commit.author();
        let (Some(name), Some(email)) = (author.name(), author.email()) else {
            continue;
        };
        let key = email.to_lowercase();
        match by_email.iter_mut().find(|c| c.email.to_lowercase() == key) {
            Some(c) => c.commits += 1,
            None => by_email.push(Contributor {
                name: name.to_string(),
                email: email.to_string(),
                commits: 1,
            }),
        }
    }
    by_email.sort_by(|a, b| b.commits.cmp(&a.commits).then(a.name.cmp(&b.name)));
    Ok(by_email)
}

/// Create a commit from the current index on top of HEAD (or as the root commit
/// on an unborn branch). When `identity` is given the commit is authored and
/// committed as that identity. Returns the new commit's info.
pub fn create_commit(
    repo: &Repository,
    message: &str,
    identity: Option<&Identity>,
) -> Result<CommitInfo, CommitmentError> {
    if message.trim().is_empty() {
        return Err(CommitmentError::InvalidPath(
            "commit message must not be empty".into(),
        ));
    }
    let sig = signature(repo, identity)?;
    let mut index = repo.index()?;
    let tree_id = index.write_tree()?;
    let tree = repo.find_tree(tree_id)?;

    let parents: Vec<git2::Commit> = match repo.head() {
        Ok(head) => vec![head.peel_to_commit()?],
        Err(e) if e.code() == git2::ErrorCode::UnbornBranch => vec![],
        Err(e) => return Err(e.into()),
    };
    let parent_refs: Vec<&git2::Commit> = parents.iter().collect();

    let oid =
        super::signing::write_commit(repo, Some("HEAD"), &sig, &sig, message, &tree, &parent_refs)?;
    let commit = repo.find_commit(oid)?;
    Ok(commit_info(&commit))
}

/// Commit as `git commit -m` does, hooks included: pre-commit (which may
/// restage files, as lint-staged does), prepare-commit-msg and commit-msg
/// (which may rewrite the message), then post-commit. `verify: false` skips
/// pre-commit and commit-msg, like `--no-verify`.
pub fn commit_with_hooks(
    repo: &Repository,
    message: &str,
    identity: Option<&Identity>,
    verify: bool,
) -> Result<CommitInfo, CommitmentError> {
    if message.trim().is_empty() {
        return Err(CommitmentError::InvalidPath(
            "commit message must not be empty".into(),
        ));
    }
    let message = run_pre_commit_hooks(repo, message, verify, &["message"])?;
    let info = create_commit(repo, &message, identity)?;
    // Too late to stop the commit: like git, ignore how it ends.
    let _ = super::hooks::run(repo, "post-commit", &[], None);
    Ok(info)
}

/// The hooks git runs before writing a commit, in its order: pre-commit (then
/// the index is re-read, for lint-staged's restaging), prepare-commit-msg with
/// `source` (`message`, or `commit HEAD` for an amend), commit-msg. Returns
/// the message as the hooks left it. `verify: false` skips pre-commit and
/// commit-msg, like `--no-verify`.
fn run_pre_commit_hooks(
    repo: &Repository,
    message: &str,
    verify: bool,
    source: &[&str],
) -> Result<String, CommitmentError> {
    use super::hooks;
    if verify {
        hooks::run(repo, "pre-commit", &[], None)?;
        // Pick up anything the hook staged.
        repo.index()?.read(false)?;
    }
    let msg_file = repo.path().join("COMMIT_EDITMSG");
    std::fs::write(&msg_file, message)?;
    let file = msg_file.to_string_lossy().into_owned();
    let mut args = vec![file.as_str()];
    args.extend_from_slice(source);
    hooks::run(repo, "prepare-commit-msg", &args, None)?;
    if verify {
        hooks::run(repo, "commit-msg", &[&file], None)?;
    }
    let message = std::fs::read_to_string(&msg_file)?;
    let message = message.trim_end();
    if message.trim().is_empty() {
        return Err(CommitmentError::Refused(
            "A hook left the commit message empty, so nothing was committed.".into(),
        ));
    }
    Ok(message.to_string())
}

/// Amend as `git commit --amend` does, hooks included: pre-commit,
/// prepare-commit-msg (`commit HEAD`), commit-msg, then post-commit and
/// post-rewrite (`amend`, with `old new` on stdin). `verify: false` skips
/// pre-commit and commit-msg, like `--no-verify`.
pub fn amend_with_hooks(
    repo: &Repository,
    message: Option<&str>,
    identity: Option<&Identity>,
    verify: bool,
) -> Result<CommitInfo, CommitmentError> {
    let old = repo.head()?.peel_to_commit()?;
    let message = match message {
        Some(m) => m.to_string(),
        None => old.message().unwrap_or_default().to_string(),
    };
    let message = run_pre_commit_hooks(repo, &message, verify, &["commit", "HEAD"])?;
    let info = amend_commit(repo, Some(&message), identity)?;
    let _ = super::hooks::run(repo, "post-commit", &[], None);
    let rewritten = format!("{} {}\n", old.id(), info.oid);
    let _ = super::hooks::run(repo, "post-rewrite", &["amend"], Some(&rewritten));
    Ok(info)
}

/// Amend HEAD with the current index tree and (optionally) a new message.
pub fn amend_commit(
    repo: &Repository,
    message: Option<&str>,
    identity: Option<&Identity>,
) -> Result<CommitInfo, CommitmentError> {
    let head = repo.head()?;
    let commit = head.peel_to_commit()?;
    let mut index = repo.index()?;
    let tree_id = index.write_tree()?;
    let tree = repo.find_tree(tree_id)?;

    // Refresh the committer (name + timestamp) on amend, matching
    // `git commit --amend`; the original author is preserved (committer = None
    // would keep the stale committer).
    let committer = signature(repo, identity)?;
    let parents: Vec<git2::Commit> = commit.parents().collect();
    let parent_refs: Vec<&git2::Commit> = parents.iter().collect();
    let message = match message {
        Some(m) => m.to_string(),
        None => commit.message().unwrap_or_default().to_string(),
    };
    // Not `Some("HEAD")`: HEAD is the commit being replaced, not its parent.
    let new_oid = super::signing::write_commit(
        repo,
        None,
        &commit.author(),
        &committer,
        &message,
        &tree,
        &parent_refs,
    )?;
    super::signing::move_ref(repo, "HEAD", new_oid, &message, "commit (amend)")?;
    let new_commit = repo.find_commit(new_oid)?;
    Ok(commit_info(&new_commit))
}

/// Build the serialisable `CommitInfo` from a `git2::Commit`.
pub fn commit_info(commit: &git2::Commit) -> CommitInfo {
    let author = commit.author();
    let summary = commit.summary().unwrap_or_default().to_string();
    let full = commit.message().unwrap_or_default();
    // Body = everything after the first blank line (the subject/body separator),
    // matching how `summary()` collapses the first paragraph. Splitting on the
    // first '\n' instead would leak a multi-line subject into the body.
    let body = full
        .split_once("\n\n")
        .map(|(_, rest)| rest.trim_start_matches('\n').trim_end().to_string())
        .unwrap_or_default();
    let oid = commit.id().to_string();
    CommitInfo {
        short_oid: oid.chars().take(7).collect(),
        oid,
        summary,
        body,
        author: author.name().unwrap_or_default().to_string(),
        author_email: author.email().unwrap_or_default().to_string(),
        timestamp: commit.time().seconds(),
        parents: commit.parent_ids().map(|p| p.to_string()).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::stage::stage_file;
    use crate::git::status::get_status;
    use crate::git::test_support::{init_repo, write_file};

    fn stage(repo: &Repository, file: &str, text: &str) {
        std::fs::write(repo.workdir().unwrap().join(file), text).unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(std::path::Path::new(file)).unwrap();
        index.write().unwrap();
    }

    #[test]
    fn hooks_can_stop_restage_and_reword_a_commit() {
        use crate::git::hooks::install;
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        stage(&repo, "a.txt", "1");

        install(&repo, "pre-commit", "echo 'eslint: 1 error'; exit 1");
        let err = commit_with_hooks(&repo, "add a", None, true).unwrap_err();
        assert!(
            matches!(err, CommitmentError::HookFailed { ref output, .. } if output == "eslint: 1 error")
        );
        assert!(repo.head().is_err(), "nothing committed");

        // --no-verify skips it; prepare-commit-msg still runs.
        install(
            &repo,
            "prepare-commit-msg",
            "echo '[ABC-1] '$(cat \"$1\") > \"$1\"",
        );
        let info = commit_with_hooks(&repo, "add a", None, false).unwrap();
        assert_eq!(
            repo.find_commit(git2::Oid::from_str(&info.oid).unwrap())
                .unwrap()
                .message(),
            Some("[ABC-1] add a")
        );

        // pre-commit restages (as lint-staged does); commit-msg rewrites.
        install(&repo, "pre-commit", "echo fixed > b.txt && git add b.txt");
        std::fs::remove_file(repo.path().join("hooks/prepare-commit-msg")).unwrap();
        install(&repo, "commit-msg", "echo 'add b (checked)' > \"$1\"");
        install(&repo, "post-commit", "touch post-commit-ran");
        stage(&repo, "b.txt", "broken");
        let info = commit_with_hooks(&repo, "add b", None, true).unwrap();
        let commit = repo
            .find_commit(git2::Oid::from_str(&info.oid).unwrap())
            .unwrap();
        assert_eq!(commit.message(), Some("add b (checked)"));
        let blob = commit
            .tree()
            .unwrap()
            .get_path(std::path::Path::new("b.txt"))
            .unwrap()
            .id();
        assert_eq!(repo.find_blob(blob).unwrap().content(), b"fixed\n");
        assert!(repo.workdir().unwrap().join("post-commit-ran").exists());
    }

    #[test]
    fn amend_runs_the_same_hooks_and_post_rewrite() {
        use crate::git::hooks::install;
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        stage(&repo, "a.txt", "1");
        let first = commit_with_hooks(&repo, "add a", None, true).unwrap();

        // A failing pre-commit stops the amend; HEAD stays.
        install(&repo, "pre-commit", "echo 'lint failed'; exit 1");
        stage(&repo, "a.txt", "2");
        let err = amend_with_hooks(&repo, Some("add a, twice"), None, true).unwrap_err();
        assert!(
            matches!(err, CommitmentError::HookFailed { ref output, .. } if output == "lint failed")
        );
        assert_eq!(
            repo.head().unwrap().target().unwrap().to_string(),
            first.oid
        );

        // --no-verify skips it. prepare-commit-msg is told it's an amend
        // (`commit HEAD`), and post-rewrite gets `old new` on stdin.
        install(
            &repo,
            "prepare-commit-msg",
            "echo \"$(cat \"$1\") ($2 $3)\" > \"$1\"",
        );
        install(&repo, "post-rewrite", "cat > rewritten-$1");
        let info = amend_with_hooks(&repo, Some("add a, twice"), None, false).unwrap();
        let commit = repo
            .find_commit(git2::Oid::from_str(&info.oid).unwrap())
            .unwrap();
        assert_eq!(commit.message(), Some("add a, twice (commit HEAD)"));
        assert_eq!(commit.parent_count(), 0, "replaced, not added on top");
        let rewritten =
            std::fs::read_to_string(repo.workdir().unwrap().join("rewritten-amend")).unwrap();
        assert_eq!(rewritten, format!("{} {}\n", first.oid, info.oid));

        // With verify and a passing commit-msg that rewords it.
        std::fs::remove_file(repo.path().join("hooks/pre-commit")).unwrap();
        std::fs::remove_file(repo.path().join("hooks/prepare-commit-msg")).unwrap();
        install(&repo, "commit-msg", "echo 'reworded' > \"$1\"");
        let info = amend_with_hooks(&repo, None, None, true).unwrap();
        let commit = repo
            .find_commit(git2::Oid::from_str(&info.oid).unwrap())
            .unwrap();
        assert_eq!(commit.message(), Some("reworded"));
    }

    #[test]
    fn set_git_identity_saves_name_and_email_for_this_repo() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        set_git_identity(&repo, " Ada Lovelace ", "ada@example.com", false).unwrap();
        let who = git_identity(&repo).unwrap();
        assert_eq!(who.name, "Ada Lovelace");
        assert_eq!(who.email, "ada@example.com");
        assert_eq!(
            user_signature(&repo).unwrap().email(),
            Some("ada@example.com")
        );
        assert!(set_git_identity(&repo, "", "x@y", false).is_err());
        assert!(set_git_identity(&repo, "A", "  ", false).is_err());
    }

    #[test]
    fn identity_required_is_a_plain_sentence_with_its_own_code() {
        let e: crate::error::AppError = CommitmentError::IdentityRequired.into();
        assert_eq!(e.code, "IDENTITY_REQUIRED");
        assert!(e.message.contains("name and email"));
    }

    #[test]
    fn contributors_are_grouped_by_email_most_commits_first() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        assert!(contributors(&repo, 100).unwrap().is_empty());
        let dir = repo.workdir().unwrap().to_path_buf();
        let commit_as = |name: &str, email: &str, n: u8| {
            write_file(&dir, "f.txt", &format!("{name}{n}"));
            stage_file(&repo, "f.txt").unwrap();
            let who = Identity { name, email };
            create_commit(&repo, &format!("c{n}"), Some(&who)).unwrap();
        };
        commit_as("Ann", "ann@example.com", 1);
        commit_as("Bo", "bo@example.com", 2);
        commit_as("Ann", "ANN@example.com", 3);
        let people = contributors(&repo, 100).unwrap();
        assert_eq!(people.len(), 2);
        assert_eq!(people[0].name, "Ann");
        assert_eq!(people[0].commits, 2);
        assert_eq!(people[1].email, "bo@example.com");
    }

    #[test]
    fn create_commit_on_unborn_branch_makes_root_commit() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        write_file(repo.workdir().unwrap(), "a.txt", "hi");
        stage_file(&repo, "a.txt").unwrap();

        let info = create_commit(&repo, "first commit", None).unwrap();
        assert_eq!(info.summary, "first commit");
        assert!(info.parents.is_empty());

        let status = get_status(&repo).unwrap();
        assert!(status.staged.is_empty());
        assert!(status.unstaged.is_empty());
    }

    #[test]
    fn create_commit_rejects_empty_message() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        write_file(repo.workdir().unwrap(), "a.txt", "hi");
        stage_file(&repo, "a.txt").unwrap();
        let err = create_commit(&repo, "   ", None).unwrap_err();
        assert!(matches!(err, CommitmentError::InvalidPath(_)));
    }

    #[test]
    fn second_commit_has_parent() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        write_file(repo.workdir().unwrap(), "a.txt", "one");
        stage_file(&repo, "a.txt").unwrap();
        let first = create_commit(&repo, "first", None).unwrap();

        write_file(repo.workdir().unwrap(), "b.txt", "two");
        stage_file(&repo, "b.txt").unwrap();
        let second = create_commit(&repo, "second", None).unwrap();

        assert_eq!(second.parents, vec![first.oid]);
    }

    #[test]
    fn amend_changes_message() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        write_file(repo.workdir().unwrap(), "a.txt", "one");
        stage_file(&repo, "a.txt").unwrap();
        create_commit(&repo, "typo mesage", None).unwrap();

        let amended = amend_commit(&repo, Some("fixed message"), None).unwrap();
        assert_eq!(amended.summary, "fixed message");
    }

    #[test]
    fn commit_info_splits_summary_and_body() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        write_file(repo.workdir().unwrap(), "a.txt", "one");
        stage_file(&repo, "a.txt").unwrap();
        let info = create_commit(&repo, "summary line\n\nbody paragraph here", None).unwrap();
        assert_eq!(info.summary, "summary line");
        assert_eq!(info.body, "body paragraph here");
    }

    #[test]
    fn commit_info_multiline_subject_does_not_leak_into_body() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        write_file(repo.workdir().unwrap(), "a.txt", "one");
        stage_file(&repo, "a.txt").unwrap();
        // A subject spanning two lines (no blank line before it) then a body.
        let info = create_commit(&repo, "line1\nline2\n\nreal body", None).unwrap();
        // summary() collapses the multi-line subject; body must be only the real
        // body, not a duplicate of line2.
        assert_eq!(info.body, "real body");
        assert!(!info.body.contains("line2"));
    }

    #[test]
    fn amend_refreshes_committer_timestamp() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        write_file(repo.workdir().unwrap(), "a.txt", "one");
        stage_file(&repo, "a.txt").unwrap();
        // Commit with an explicit old committer timestamp.
        let old = crate::git::test_support::sig(); // time = 1_600_000_000
        let tree = {
            let mut idx = repo.index().unwrap();
            let id = idx.write_tree().unwrap();
            repo.find_tree(id).unwrap()
        };
        repo.commit(Some("HEAD"), &old, &old, "orig", &tree, &[])
            .unwrap();

        // Amend — committer should be refreshed via repo.signature()/now().
        write_file(repo.workdir().unwrap(), "b.txt", "two");
        stage_file(&repo, "b.txt").unwrap();
        let amended = amend_commit(&repo, None, None).unwrap();
        let c = repo
            .find_commit(git2::Oid::from_str(&amended.oid).unwrap())
            .unwrap();
        // The committer time must differ from the stale 1_600_000_000 stamp
        // (repo.signature() falls back to `now`).
        assert_ne!(c.committer().when().seconds(), 1_600_000_000);
    }

    #[test]
    fn create_commit_with_identity_sets_author_and_committer() {
        let (_tmp, path) = init_repo();
        let repo = Repository::open(&path).unwrap();
        write_file(repo.workdir().unwrap(), "a.txt", "hi");
        stage_file(&repo, "a.txt").unwrap();

        let id = Identity {
            name: "Work Me",
            email: "work@example.com",
        };
        let info = create_commit(&repo, "as work", Some(&id)).unwrap();
        // The returned info reflects the author identity.
        assert_eq!(info.author, "Work Me");
        assert_eq!(info.author_email, "work@example.com");

        // Both author and committer on the raw commit are the chosen identity.
        let c = repo
            .find_commit(git2::Oid::from_str(&info.oid).unwrap())
            .unwrap();
        assert_eq!(c.author().email().unwrap(), "work@example.com");
        assert_eq!(c.committer().email().unwrap(), "work@example.com");
    }
}

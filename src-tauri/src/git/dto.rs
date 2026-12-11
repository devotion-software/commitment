//! Serialisable data-transfer objects returned across the Tauri IPC boundary.
//! These never leak `git2` types to the frontend — they are plain, `Serialize`
//! structs mirroring the TypeScript interfaces in `src/lib/types/index.ts`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FileStatus {
    New,
    Modified,
    Deleted,
    Renamed,
    Typechange,
    Conflicted,
    Ignored,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusEntry {
    pub path: String,
    pub orig_path: Option<String>,
    pub status: FileStatus,
    pub staged: bool,
    pub unstaged: bool,
    /// Lines added on this side (HEAD → index for staged entries, index →
    /// workdir for unstaged ones). Zero for binary files.
    pub additions: usize,
    /// Lines deleted on this side.
    pub deletions: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoStatus {
    pub branch: Option<String>,
    pub upstream: Option<String>,
    pub ahead: usize,
    pub behind: usize,
    pub detached: bool,
    pub staged: Vec<StatusEntry>,
    pub unstaged: Vec<StatusEntry>,
    /// The branch tracked a remote branch that is now gone (usually deleted
    /// after its pull request was merged). `upstream` is null then.
    pub upstream_gone: bool,
    /// With `upstream_gone`: where its changes already are (`main` or
    /// `origin/main`), when they all are — merged, squashed or rebased.
    pub merged_into: Option<String>,
    /// With `merged_into`: the local base branch to go back to.
    pub base_branch: Option<String>,
    /// Ahead and behind, and the upstream's tip is one this branch used to
    /// point at (it's in the branch's reflog): a rebase or amend here replaced
    /// commits already pushed, so a force push is what's wanted. False when
    /// someone else pushed: then it's a pull.
    pub upstream_rewritten: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchInfo {
    pub name: String,
    pub shorthand: String,
    pub is_head: bool,
    pub is_remote: bool,
    pub upstream: Option<String>,
    pub target_oid: Option<String>,
    /// When you last checked the branch out here (unix seconds), from HEAD's
    /// reflog. None for remote branches and ones never checked out (or whose
    /// checkout has aged out of the reflog).
    pub last_checkout: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitInfo {
    pub oid: String,
    pub short_oid: String,
    pub summary: String,
    pub body: String,
    pub author: String,
    pub author_email: String,
    pub timestamp: i64,
    pub parents: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteInfo {
    pub name: String,
    pub url: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RefKind {
    Head,
    LocalBranch,
    RemoteBranch,
    Tag,
}

/// A ref label pointing at a commit (branch/tag/HEAD), for graph badges.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RefLabel {
    pub name: String,
    pub kind: RefKind,
}

/// One node in the commit graph: a commit plus its assigned column.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphCommit {
    pub oid: String,
    pub short_oid: String,
    pub summary: String,
    pub author: String,
    pub author_email: String,
    pub timestamp: i64,
    pub parents: Vec<String>,
    /// Column (lane) this commit occupies.
    pub column: usize,
    pub refs: Vec<RefLabel>,
}

/// An edge between a commit and one of its parents (by row index into the
/// `commits` array), for drawing graph lines.
#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphEdge {
    pub from_row: usize,
    pub from_column: usize,
    pub to_row: usize,
    pub to_column: usize,
}

/// A computed commit graph: ordered commits, edges, and total lane count.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitGraph {
    pub commits: Vec<GraphCommit>,
    pub edges: Vec<GraphEdge>,
    pub columns: usize,
}

// ── M4: advanced operations ───────────────────────────────────────────────────

/// A saved stash entry.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StashEntry {
    pub index: usize,
    pub message: String,
    pub oid: String,
}

/// A worktree: the main checkout or a linked one.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorktreeInfo {
    /// The linked worktree's name (its folder under `.git/worktrees`); the
    /// main checkout's folder name.
    pub name: String,
    pub path: String,
    pub locked: bool,
    /// Why it's locked, when a reason was given.
    pub lock_reason: Option<String>,
    /// The main checkout (the one with the `.git` folder), not a linked one.
    pub main: bool,
    /// The one open in this window.
    pub current: bool,
    /// Its folder is gone (moved or deleted): only its record is left, to prune.
    pub missing: bool,
    /// The branch checked out there; None when detached (or missing).
    pub branch: Option<String>,
    /// Short id of the commit checked out there.
    pub head: Option<String>,
    /// Files with uncommitted changes there; None when it couldn't be read.
    pub changes: Option<usize>,
}

/// A submodule and its state.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SubmoduleInfo {
    pub name: String,
    pub path: String,
    pub url: Option<String>,
    pub head_oid: Option<String>,
    pub workdir_oid: Option<String>,
    /// True once the submodule has been initialised & cloned.
    pub initialized: bool,
}

/// Signature status for a commit.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignatureStatus {
    pub signed: bool,
    /// "gpg" | "ssh" | "x509" | "unknown" when signed.
    pub kind: Option<String>,
}

/// Commit-signing configuration (git config).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SigningConfig {
    pub sign_commits: bool,
    pub signing_key: Option<String>,
    /// "openpgp" | "ssh" | "x509".
    pub format: Option<String>,
}

/// Git LFS tracking status (from `.gitattributes`).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LfsStatus {
    pub patterns: Vec<String>,
}

/// Snapshot of an in-progress bisect.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BisectState {
    pub in_progress: bool,
    /// The commit currently checked out for testing.
    pub current: Option<String>,
    /// Estimated remaining candidates.
    pub remaining: usize,
    /// Set once the first bad commit is isolated.
    pub first_bad: Option<String>,
    /// Skipped commits that could be the first bad one instead (newest
    /// first): the search can't tell without testing them, as git says too.
    pub possibly_first_bad: Vec<String>,
}

// ── M5: conflict resolution ───────────────────────────────────────────────────

/// One line-region within a conflicted file.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictSection {
    /// "clean" for non-conflicting text, "conflict" for a `<<<<<<<` region.
    pub kind: String,
    /// Lines for a clean section.
    pub lines: Vec<String>,
    /// Our side of a conflict (current branch).
    pub ours: Vec<String>,
    /// Their side of a conflict (incoming).
    pub theirs: Vec<String>,
    /// Common ancestor (only present with diff3 conflict style).
    pub base: Vec<String>,
}

/// A conflicted file, split into clean and conflict sections in file order.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConflictFile {
    pub path: String,
    pub sections: Vec<ConflictSection>,
    /// True when the file had a trailing newline (preserved on resolve).
    pub trailing_newline: bool,
    /// True when markers could not be parsed (binary / already resolved) — the
    /// UI should fall back to the external editor.
    pub unparseable: bool,
    /// A binary file: it can't be merged line by line, only one side kept.
    #[serde(default)]
    pub binary: bool,
}

/// The repository's in-progress operation, if any.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OperationState {
    /// "clean" | "merge" | "cherrypick" | "revert" | "rebase" | "bisect" | "other".
    pub kind: String,
    /// Paths of files with unresolved conflicts.
    pub conflicted: Vec<String>,
    /// A rebase of ours paused on a conflict: how far it got.
    pub rebase: Option<crate::git::rebase::RebaseProgress>,
}

/// Where the current branch stands on its remote, for the Changes view's
/// "On GitHub" card.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteOverview {
    /// The upstream's tip commit ("Latest commit there").
    pub latest: Option<CommitInfo>,
    /// The base branch HEAD is compared with (`main`), if any.
    pub base: Option<String>,
    /// The ref the comparison uses: the base's remote copy (`origin/main`)
    /// when it has one, else the base.
    pub base_ref: Option<String>,
    /// HEAD is the base branch itself.
    pub on_base: bool,
    /// Commits on the base (its remote copy when there is one) not on HEAD.
    pub base_behind: Option<usize>,
    /// Commits on HEAD not on the base.
    pub base_ahead: Option<usize>,
    /// When the repo last fetched (unix seconds), from FETCH_HEAD.
    pub last_fetched: Option<i64>,
}

/// A name and email: the repo's git-config identity, or a contributor.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Person {
    pub name: String,
    pub email: String,
}

/// Someone who has committed on this branch, with how many commits.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Contributor {
    pub name: String,
    pub email: String,
    pub commits: usize,
}

/// A commit on the current branch that isn't on its remote yet, with its
/// line counts against its first parent (the Changes view's Committed card).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnpushedCommit {
    #[serde(flatten)]
    pub info: CommitInfo,
    pub additions: usize,
    pub deletions: usize,
}

/// Result of comparing two branches (base..compare).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchComparison {
    pub base: String,
    pub compare: String,
    /// Commits in `compare` not in `base` (ahead).
    pub ahead: usize,
    /// Commits in `base` not in `compare` (behind).
    pub behind: usize,
    /// The commits `compare` is ahead by (newest first, at most 200).
    pub ahead_commits: Vec<CommitInfo>,
    /// The commits `compare` is behind by (newest first, at most 200).
    pub behind_commits: Vec<CommitInfo>,
    /// Where the two split (None for unrelated histories).
    pub merge_base: Option<String>,
    /// The files are what `compare` changed since the split (else tip to tip).
    pub since_split: bool,
    /// The files that differ.
    pub files: Vec<CommitFile>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DiffLineKind {
    Context,
    Addition,
    Deletion,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffLine {
    pub kind: DiffLineKind,
    pub old_lineno: Option<u32>,
    pub new_lineno: Option<u32>,
    pub content: String,
    /// Whether this changed line is currently part of the index (staged). Only
    /// meaningful for the combined diff (`diff_file_full`); the one-sided staged/
    /// unstaged and commit diffs leave it `false`.
    pub staged: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffHunk {
    pub header: String,
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    pub lines: Vec<DiffLine>,
}

/// A file a commit changed: its +/− counts, not its lines (History lists
/// these, and fetches one file's diff when it's opened).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitFile {
    pub path: String,
    pub old_path: Option<String>,
    pub status: FileStatus,
    pub binary: bool,
    pub additions: usize,
    pub deletions: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDiff {
    pub path: String,
    pub old_path: Option<String>,
    pub status: FileStatus,
    pub binary: bool,
    pub hunks: Vec<DiffHunk>,
    /// The blob each side was read from (None for a side that doesn't exist,
    /// or one git hasn't hashed, such as a working-tree file). The diff
    /// viewer fetches an image's two versions by these.
    pub old_oid: Option<String>,
    pub new_oid: Option<String>,
}

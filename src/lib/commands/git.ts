import { invoke } from './invoke';
import type {
  CommitFile,
  UnpushedCommit,
  RemoteOverview,
  Person,
  Contributor,
  BranchComparison,
  BranchInfo,
  BranchStats,
  LineCounts,
  ProjectInfo,
  Readme,
  CommitGraph,
  CommitInfo,
  FileDiff,
  RemoteInfo,
  RepoStatus,
} from '$lib/types';

/** Outcome of a pull operation (mirrors the Rust `PullOutcome`). */
export type PullOutcome = 'upToDate' | 'fastForwarded' | 'merged' | 'rebased' | 'conflicts';

// ── Status & staging ──────────────────────────────────────────────────────────

export function getStatus(path: string): Promise<RepoStatus> {
  return invoke<RepoStatus>('get_status', { path });
}

export function stageFile(path: string, file: string): Promise<void> {
  return invoke('stage_file', { path, file });
}

export function unstageFile(path: string, file: string): Promise<void> {
  return invoke('unstage_file', { path, file });
}

/** Stage several files with one index write. */
export function stageFiles(path: string, files: string[]): Promise<void> {
  return invoke('stage_files', { path, files });
}

/** Unstage several files at once. */
export function unstageFiles(path: string, files: string[]): Promise<void> {
  return invoke('unstage_files', { path, files });
}

export function discardChanges(path: string, file: string): Promise<void> {
  return invoke('discard_changes', { path, file });
}

/** Discard several files; `stagedToo` also drops their staged changes. */
export function discardFiles(path: string, files: string[], stagedToo: boolean): Promise<void> {
  return invoke('discard_files', { path, files, stagedToo });
}

// ── Hunk / line-level staging ─────────────────────────────────────────────────

export function stageHunk(path: string, file: string, hunk: number): Promise<void> {
  return invoke('stage_hunk', { path, file, hunk });
}

export function unstageHunk(path: string, file: string, hunk: number): Promise<void> {
  return invoke('unstage_hunk', { path, file, hunk });
}

export function discardHunk(path: string, file: string, hunk: number): Promise<void> {
  return invoke('discard_hunk', { path, file, hunk });
}

export function stageLines(
  path: string,
  file: string,
  hunk: number,
  lines: number[],
): Promise<void> {
  return invoke('stage_lines', { path, file, hunk, lines });
}

export function unstageLines(
  path: string,
  file: string,
  hunk: number,
  lines: number[],
): Promise<void> {
  return invoke('unstage_lines', { path, file, hunk, lines });
}

export function discardLines(
  path: string,
  file: string,
  hunk: number,
  lines: number[],
): Promise<void> {
  return invoke('discard_lines', { path, file, hunk, lines });
}

// ── Diff ──────────────────────────────────────────────────────────────────────

/** One hunk's checked (staged) changed-line ordinals, for GHD-style staging. */
export interface LineSelection {
  hunk: number;
  lines: number[];
}

/** Combined HEAD→worktree diff with each changed line flagged staged or not. */
export function getFileDiffFull(path: string, file: string): Promise<FileDiff> {
  return invoke<FileDiff>('get_file_diff_full', { path, file });
}

/** One side of an image diff as raw bytes: blob `oid` if the repository has
 *  it, else the working-tree `file` (a repo-relative path). */
export function readImage(
  path: string,
  oid: string | null,
  file: string | null,
): Promise<ArrayBuffer> {
  return invoke<ArrayBuffer>('read_image', { path, oid, file });
}

/** Rebuild a file's staged content to exactly HEAD + the checked lines. */
export function setStagedLines(
  path: string,
  file: string,
  selections: LineSelection[],
): Promise<void> {
  return invoke('set_staged_lines', { path, file, selections });
}

/** Discard the selected combined-diff lines, reverting them to HEAD. */
export function discardSelectedLines(
  path: string,
  file: string,
  selections: LineSelection[],
): Promise<void> {
  return invoke('discard_selected_lines', { path, file, selections });
}

export function getFileDiff(path: string, file: string, staged: boolean): Promise<FileDiff> {
  return invoke<FileDiff>('get_file_diff', { path, file, staged });
}

// ── Commit ────────────────────────────────────────────────────────────────────

/** An explicit author/committer identity chosen for a commit. */
export interface CommitAuthor {
  name: string;
  email: string;
}

export function createCommit(
  path: string,
  message: string,
  author: CommitAuthor | null = null,
  verify = true,
): Promise<CommitInfo> {
  return invoke<CommitInfo>('create_commit', {
    path,
    message,
    authorName: author?.name ?? null,
    authorEmail: author?.email ?? null,
    verify,
  });
}

/** Amend HEAD, running the commit hooks as `git commit --amend` does;
 *  `verify: false` skips pre-commit and commit-msg (`--no-verify`). */
export function amendCommit(
  path: string,
  message: string | null,
  author: CommitAuthor | null = null,
  verify = true,
): Promise<CommitInfo> {
  return invoke<CommitInfo>('amend_commit', {
    path,
    message,
    authorName: author?.name ?? null,
    authorEmail: author?.email ?? null,
    verify,
  });
}

// ── Branches ──────────────────────────────────────────────────────────────────

export function listBranches(path: string): Promise<BranchInfo[]> {
  return invoke<BranchInfo[]>('list_branches', { path });
}

export function branchStats(path: string): Promise<BranchStats[]> {
  return invoke<BranchStats[]>('branch_stats', { path });
}

/** Branch stats from what's already known: branches whose squash / rebase
 *  merge check hasn't been done yet come back with `mergeChecking`. */
export function branchStatsQuick(path: string): Promise<BranchStats[]> {
  return invoke<BranchStats[]>('branch_stats_quick', { path });
}

/** Do the merge checks `branchStatsQuick` left pending (a few threads, in the
 *  background); resolves with how many were done. */
export function checkBranchMerges(path: string): Promise<number> {
  return invoke<number>('check_branch_merges', { path });
}

// ── Project overview ──────────────────────────────────────────────────────────

export function projectInfo(path: string): Promise<ProjectInfo> {
  return invoke<ProjectInfo>('project_info', { path });
}

export function projectLineCounts(path: string): Promise<LineCounts> {
  return invoke<LineCounts>('project_line_counts', { path });
}

export function projectReadme(path: string): Promise<Readme | null> {
  return invoke<Readme | null>('project_readme', { path });
}

export function createBranch(
  path: string,
  name: string,
  startPoint: string | null = null,
): Promise<BranchInfo> {
  return invoke<BranchInfo>('create_branch', { path, name, startPoint });
}

export function checkoutBranch(path: string, name: string): Promise<void> {
  return invoke('checkout_branch', { path, name });
}

export function deleteBranch(path: string, name: string): Promise<void> {
  return invoke('delete_branch', { path, name });
}

export function renameBranch(
  path: string,
  oldName: string,
  newName: string,
  force = false,
): Promise<void> {
  return invoke('rename_branch', { path, old: oldName, new: newName, force });
}

// ── Remotes ───────────────────────────────────────────────────────────────────

export function listRemotes(path: string): Promise<RemoteInfo[]> {
  return invoke<RemoteInfo[]>('list_remotes', { path });
}

export function addRemote(path: string, name: string, url: string): Promise<void> {
  return invoke('add_remote', { path, name, url });
}

/** A tag (Branches › Tags). */
export interface TagInfo {
  name: string;
  /** The commit it marks. */
  target: string;
  annotated: boolean;
  message: string | null;
  /** Unix seconds. */
  timestamp: number;
}

export function listTags(path: string): Promise<TagInfo[]> {
  return invoke<TagInfo[]>('list_tags', { path });
}

/** Annotated when there's a message, lightweight otherwise. */
export function createTag(
  path: string,
  name: string,
  oid: string,
  message: string | null,
): Promise<void> {
  return invoke('create_tag', { path, name, oid, message });
}

export function deleteTag(path: string, name: string): Promise<void> {
  return invoke('delete_tag', { path, name });
}

export function checkoutTag(path: string, name: string): Promise<void> {
  return invoke('checkout_tag', { path, name });
}

/** Push a tag to `remote`, or delete it there. */
export function pushTag(path: string, remote: string, name: string, del = false): Promise<void> {
  return invoke('push_tag', { path, remote, name, delete: del });
}

export function renameRemote(path: string, name: string, newName: string): Promise<void> {
  return invoke('rename_remote', { path, name, newName });
}

export function removeRemote(path: string, name: string): Promise<void> {
  return invoke('remove_remote', { path, name });
}

export function setRemoteUrl(path: string, name: string, url: string): Promise<void> {
  return invoke('set_remote_url', { path, name, url });
}

/** Make `branch` track `upstream` ("origin/main"), or nothing when null. */
export function setUpstream(path: string, branch: string, upstream: string | null): Promise<void> {
  return invoke('set_upstream', { path, branch, upstream });
}

/** How far a fetch, pull or push has got (the `transfer-progress` event). */
export interface TransferProgress {
  path: string;
  op: 'fetch' | 'pull' | 'push';
  phase: 'receiving' | 'sending';
  done: number;
  total: number;
  bytes: number;
}

export const TRANSFER_EVENT = 'transfer-progress';

/** Add a line to the repository's .gitignore; false when it was there. */
export function addToGitignore(path: string, pattern: string): Promise<boolean> {
  return invoke<boolean>('add_to_gitignore', { path, pattern });
}

/** Stop the fetch, pull or push running in `path`. */
export function cancelTransfer(path: string): Promise<void> {
  return invoke('cancel_transfer', { path });
}

export function fetch(path: string, remote: string): Promise<void> {
  return invoke('fetch', { path, remote });
}

export function pull(path: string, remote: string): Promise<PullOutcome> {
  return invoke<PullOutcome>('pull', { path, remote });
}

/** `verify: false` skips the pre-push hook (`--no-verify`). */
export function push(path: string, remote: string, force = false, verify = true): Promise<void> {
  return invoke('push', { path, remote, force, verify });
}

/** Push the current branch only up to commit `oid`; newer commits stay local. */
export function pushToCommit(
  path: string,
  remote: string,
  oid: string,
  verify = true,
): Promise<void> {
  return invoke('push_to_commit', { path, remote, oid, verify });
}

// ── History / graph ─────────────────────────────────────────────────────────

/** One step in a reflog: where HEAD or a branch pointed, and why. */
export interface ReflogEntry {
  index: number;
  oid: string;
  /** Where it pointed before (null: the step made it). */
  oldOid: string | null;
  /** git's name for the step: "commit", "commit (amend)", "reset", "rebase (finish)"… */
  action: string;
  detail: string;
  summary: string;
  timestamp: number;
}

export interface LastOperation {
  /** The branch it moved (null: a detached HEAD). */
  branch: string | null;
  entry: ReflogEntry;
  /** Undoing it keeps the files (a commit or amend: its changes come back staged). */
  keepsChanges: boolean;
}

/** Where `name` (HEAD or a local branch) has pointed, newest first. */
export function reflog(path: string, name: string, limit = 500): Promise<ReflogEntry[]> {
  return invoke<ReflogEntry[]>('reflog', { path, name, limit });
}

/** The last step of the branch checked out, if it can be undone. */
export function lastOperation(path: string): Promise<LastOperation | null> {
  return invoke<LastOperation | null>('last_operation', { path });
}

/** Put `name` (HEAD or a local branch) back at `oid`. The branch checked out
 *  takes its files along (refused with uncommitted changes), unless `keepChanges`. */
export function restoreRef(
  path: string,
  name: string,
  oid: string,
  keepChanges: boolean,
): Promise<void> {
  return invoke<void>('restore_ref', { path, name, oid, keepChanges });
}

/** A run of a file's lines last changed by one commit (blame). */
export interface BlameHunk {
  /** First line (1-based) and how many. */
  start: number;
  lines: number;
  oid: string;
  shortOid: string;
  summary: string;
  author: string;
  timestamp: number;
}

export interface Blame {
  path: string;
  /** The commit blamed at. */
  at: string;
  lines: string[];
  hunks: BlameHunk[];
}

/** Who last changed each line of `file`, as it is in `rev` (HEAD if null). */
export function blameFile(path: string, file: string, rev: string | null = null): Promise<Blame> {
  return invoke<Blame>('blame_file', { path, file, rev });
}

/** Commits from HEAD that changed one file, newest first. */
export function fileHistory(path: string, file: string): Promise<string[]> {
  return invoke<string[]>('file_history', { path, file });
}

/** The commit graph: every branch, or with `scope: 'branch'` just HEAD and
 *  the base branch (History's "This branch + main"). */
export function getCommitGraph(
  path: string,
  limit?: number,
  scope?: 'branch' | 'all',
): Promise<CommitGraph> {
  return invoke<CommitGraph>('get_commit_graph', {
    path,
    limit: limit ?? null,
    scope: scope ?? null,
  });
}

export function getCommit(path: string, oid: string): Promise<CommitInfo> {
  return invoke<CommitInfo>('get_commit', { path, oid });
}

/** The files a commit changed, with +/− counts (no lines). */
export function getCommitFiles(path: string, oid: string): Promise<CommitFile[]> {
  return invoke<CommitFile[]>('get_commit_files', { path, oid });
}

/** One file's diff in a commit. */
export function getCommitFileDiff(path: string, oid: string, file: string): Promise<FileDiff> {
  return invoke<FileDiff>('get_commit_file_diff', { path, oid, file });
}

/** What History's search looks for; every part given must match. */
export interface SearchSpec {
  /** In the message, author or the start of the SHA. */
  text: string;
  /** A file or folder the commit changed. */
  path: string;
  /** Changed text: how often it appears changed (git log -S), or with
   *  `regex`, an added or removed line matches (git log -G). */
  content: string;
  regex: boolean;
  allBranches: boolean;
  limit: number;
}

export interface SearchResult {
  commits: CommitInfo[];
  /** Commits looked at. */
  scanned: number;
  /** Stopped at the limit: there may be more. */
  more: boolean;
}

/** Search the whole history (a newer search for the repository stops this
 *  one, which then fails). */
export function searchHistory(path: string, spec: SearchSpec): Promise<SearchResult> {
  return invoke<SearchResult>('search_history', { path, spec });
}

export function searchCommits(path: string, query: string, limit?: number): Promise<CommitInfo[]> {
  return invoke<CommitInfo[]>('search_commits', { path, query, limit: limit ?? null });
}

export function listTreeFiles(path: string, limit?: number): Promise<string[]> {
  return invoke<string[]>('list_tree_files', { path, limit: limit ?? null });
}

/** The repo's git-config identity (`user.name` / `user.email`), if set. */
export function gitIdentity(path: string): Promise<Person | null> {
  return invoke<Person | null>('git_identity', { path });
}

/** Save `user.name` / `user.email`: in the global git config, or this repo's. */
export function setGitIdentity(
  path: string,
  name: string,
  email: string,
  global: boolean,
): Promise<Person> {
  return invoke<Person>('set_git_identity', { path, name, email, global });
}

/** The message git's `commit.template` starts from (comments left out), or
 *  null when none is set. */
export function commitTemplate(path: string): Promise<string | null> {
  return invoke<string | null>('commit_template', { path });
}

/** Recent authors on HEAD, most commits first (for co-author trailers). */
export function contributors(path: string): Promise<Contributor[]> {
  return invoke<Contributor[]>('contributors', { path });
}

/** Push any local branch (Branches › Publish), setting its upstream. */
/** What updating a branch that isn't checked out from its remote did. */
export type BranchPullOutcome =
  | { kind: 'upToDate' }
  | { kind: 'fastForwarded'; commits: number }
  | { kind: 'diverged'; ahead: number; behind: number }
  | { kind: 'noUpstream' }
  | { kind: 'checkedOut'; path: string };

/** How a pull combines diverged changes (git's `pull.rebase` / `pull.ff`). */
export type PullStrategy = 'merge' | 'rebase' | 'fastForwardOnly';

export interface PullSettings {
  /** What a pull of the current branch does. */
  effective: PullStrategy;
  /** Set in this repository's git config, if at all. */
  repo: PullStrategy | null;
  /** Set in your global git config, if at all. */
  global: PullStrategy | null;
}

export function pullSettings(path: string): Promise<PullSettings> {
  return invoke<PullSettings>('pull_settings', { path });
}

/** Set how pulls combine diverged changes, in this repository's git config or
 *  your global one; null clears it there. */
export function setPullStrategy(
  path: string,
  level: 'repo' | 'global',
  strategy: PullStrategy | null,
): Promise<PullSettings> {
  return invoke<PullSettings>('set_pull_strategy', { path, level, strategy });
}

/** Update local branch `branch` (not checked out) from its remote branch,
 *  leaving the current branch and working tree alone. */
export function pullBranch(path: string, branch: string): Promise<BranchPullOutcome> {
  return invoke<BranchPullOutcome>('pull_branch', { path, branch });
}

export function pushBranch(path: string, remote: string, branch: string): Promise<void> {
  return invoke('push_branch', { path, remote, branch });
}

/** Delete `branch` on `remote` (GitHub / GitLab) and its remote-tracking ref. */
export function deleteRemoteBranch(path: string, remote: string, branch: string): Promise<void> {
  return invoke('delete_remote_branch', { path, remote, branch });
}

/** Switch to a remote branch via a local tracking copy; returns its name. */
export function checkoutRemoteBranch(path: string, branch: string): Promise<string> {
  return invoke<string>('checkout_remote_branch', { path, branch });
}

/** Merge a branch into the current one. */
export function mergeBranch(path: string, branch: string): Promise<PullOutcome> {
  return invoke<PullOutcome>('merge_branch', { path, branch });
}

/** Where the current branch stands on its remote. */
export function remoteOverview(path: string): Promise<RemoteOverview> {
  return invoke<RemoteOverview>('remote_overview', { path });
}

/** Commits on HEAD not on its remote yet (newest first, at most `limit`). */
export function unpushedCommits(path: string, limit?: number): Promise<UnpushedCommit[]> {
  return invoke<UnpushedCommit[]>('unpushed_commits', { path, limit });
}

/** Compare `compare` with `base`. `sinceSplit` (the default): the files are
 *  what `compare` changed since the two split, as a pull request shows them;
 *  otherwise tip to tip. */
export function compareBranches(
  path: string,
  base: string,
  compare: string,
  sinceSplit = true,
): Promise<BranchComparison> {
  return invoke<BranchComparison>('compare_branches', { path, base, compare, sinceSplit });
}

/** One file's diff in a comparison (see `compareBranches`). */
export function compareFileDiff(
  path: string,
  base: string,
  compare: string,
  sinceSplit: boolean,
  file: string,
): Promise<FileDiff> {
  return invoke<FileDiff>('compare_file_diff', { path, base, compare, sinceSplit, file });
}

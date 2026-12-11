/** Shared frontend types for Commitment. Mirrors the serialisable DTOs returned
 *  by the Rust backend over Tauri IPC. */

/** Structured error surfaced from the backend (see src-tauri/src/error.rs). */
export interface AppError {
  code: string;
  message: string;
  detail: string | null;
}

/** Selectable UI theme. `system` follows the OS preference. */
export type Theme =
  | 'graphite'
  | 'espresso'
  | 'daylight'
  | 'match-system'
  | 'system'
  | 'light'
  | 'dark'
  | 'high-contrast';

/** A single open repository, rendered as a tab in the workspace. */
export interface RepoTab {
  /** Absolute path to the repository working directory. */
  path: string;
  /** Display name (usually the directory basename). */
  name: string;
}

// ── Git DTOs (M1) ───────────────────────────────────────────────────────────

export type FileStatus =
  'new' | 'modified' | 'deleted' | 'renamed' | 'typechange' | 'conflicted' | 'ignored';

/** One entry in the working-tree / index status. */
export interface StatusEntry {
  path: string;
  /** Original path for renames. */
  origPath: string | null;
  status: FileStatus;
  /** Present in the staging area (index). */
  staged: boolean;
  /** Present as an unstaged working-tree change. */
  unstaged: boolean;
  /** Lines added on this entry's side (HEAD → index when staged, index →
   *  workdir when unstaged). Zero for binary files. */
  additions: number;
  /** Lines deleted on this entry's side. */
  deletions: number;
}

/** Full repository status snapshot. */
export interface RepoStatus {
  /** Current branch shorthand, or null when detached / unborn. */
  branch: string | null;
  /** Upstream tracking branch shorthand, if any. */
  upstream: string | null;
  ahead: number;
  behind: number;
  /** True when HEAD points at a commit with no branch. */
  detached: boolean;
  staged: StatusEntry[];
  unstaged: StatusEntry[];
  /** It tracked a remote branch that is now gone (usually deleted after its
   *  pull request was merged); `upstream` is null then. */
  upstreamGone?: boolean;
  /** With `upstreamGone`: where its changes already are (`main` or
   *  `origin/main`), when they all are — merged, squashed or rebased. */
  mergedInto?: string | null;
  /** With `mergedInto`: the local base branch to go back to. */
  baseBranch?: string | null;
  /** Diverged because this branch was rewritten here (rebase, amend) after
   *  it was pushed: a force push is what's wanted. False when someone else
   *  pushed: then it's a pull. */
  upstreamRewritten?: boolean;
}

/** A branch (local or remote-tracking). */
export interface BranchInfo {
  name: string;
  /** Short name without refs/heads/ or refs/remotes/ prefix. */
  shorthand: string;
  isHead: boolean;
  isRemote: boolean;
  upstream: string | null;
  targetOid: string | null;
  /** When you last checked it out here (unix seconds, from HEAD's reflog);
   *  null for remote branches and ones never checked out. Optional so older
   *  fixtures still type-check. */
  lastCheckout?: number | null;
}

/** Per-branch stats for the Branches view. */
export interface BranchStats {
  name: string;
  isHead: boolean;
  /** Unix seconds. */
  lastCommitTime: number | null;
  lastCommitAuthor: string | null;
  lastCommitSummary: string | null;
  /** Authors of the branch's own commits (vs `base`; once merged, those it had before), most commits first. */
  authors: { name: string; commits: number }[];
  base: string | null;
  baseAhead: number | null;
  baseBehind: number | null;
  /** Whether all its changes are in the base — `squashed` covers squash and
   *  rebase merges; `new`: nothing ever committed on it yet (just created).
   *  Null for the base itself / no base. */
  mergeState: 'merged' | 'squashed' | 'notMerged' | 'new' | null;
  /** Whether it was squash- or rebase-merged is still being worked out (in
   *  the background — `checkBranchMerges`); `mergeState` is null until then. */
  mergeChecking?: boolean;
  /** The ref it was found merged into (`main` or `origin/main`). */
  mergedInto: string | null;
  upstream: string | null;
  /** An upstream is configured but the remote branch is gone. */
  upstreamGone: boolean;
  ahead: number | null;
  behind: number | null;
  checkedOutAt: string | null;
  /** Uncommitted changes where it's checked out; null when not checked out. */
  dirty: boolean | null;
  stashes: number;
  /** Oldest local reflog entry (unix seconds) — roughly when it was created. */
  createdTime: number | null;
  /** A remote branch with no local copy; `name` is then e.g. `origin/x`. */
  remoteOnly: boolean;
}

/** Overview of a saved project for the full-size projects page. */
export interface ProjectInfo {
  branch: string | null;
  detached: boolean;
  upstream: string | null;
  /** Its remote branch is gone (see RepoStatus). */
  upstreamGone: boolean;
  /** With `upstreamGone`: where its changes already are, when they all are. */
  mergedInto: string | null;
  ahead: number;
  behind: number;
  /** Files with staged changes. */
  staged: number;
  /** Tracked files with unstaged changes. */
  modified: number;
  untracked: number;
  conflicted: number;
  remotes: RemoteInfo[];
  localBranches: number;
  tags: number;
  stashes: number;
  /** Unix seconds. */
  lastCommitTime: number | null;
  lastCommitAuthor: string | null;
  lastCommitSummary: string | null;
  /** Commits reachable from HEAD; a lower bound when `commitCountCapped`. */
  commitCount: number;
  commitCountCapped: boolean;
  /** Most frequent committers, most commits first. */
  committers: { name: string; commits: number }[];
  committerCount: number;
  /** README file name at the top of the working tree. */
  readme: string | null;
  /** HEAD commit id; line counts are cached per HEAD. */
  headOid: string | null;
}

/** Lines of code in a project's tracked files, by language. */
export interface LineCounts {
  totalLines: number;
  files: number;
  /** Most lines first, with an "Other" bucket last. */
  languages: { name: string; files: number; lines: number }[];
  /** Stopped at the file limit, so the counts are a lower bound. */
  capped: boolean;
}

/** A project's README. */
export interface Readme {
  name: string;
  content: string;
}

/** A single commit summary for history views. */
export interface CommitInfo {
  oid: string;
  shortOid: string;
  summary: string;
  body: string;
  author: string;
  authorEmail: string;
  /** Unix seconds. */
  timestamp: number;
  parents: string[];
}

/** A file in a stash. */
export interface StashFile {
  path: string;
  status: FileStatus;
  additions: number;
  deletions: number;
  /** Restoring onto HEAD would conflict in this file. */
  conflicts: boolean;
}

/** Everything the Stashes view shows about a stash (SPEC §6). */
export interface StashInfo {
  index: number;
  oid: string;
  /** The user's message, without git's "WIP on <branch>:" prefix. */
  summary: string;
  /** The branch it was made on. */
  branch: string | null;
  timestamp: number;
  baseOid: string;
  baseSummary: string;
  /** Commits the branch has gained since (null if the branch is gone). */
  branchCommitsSince: number | null;
  /** The branch is gone here but a remote still has it (`origin/x`). */
  remoteBranch?: string | null;
  hasStaged: boolean;
  hasUnstaged: boolean;
  newFiles: number;
  files: StashFile[];
  /** Files where restoring onto HEAD would conflict (a dry run). */
  conflicts: string[];
}

/** Where the current branch stands on its remote (the "On GitHub" card). */
export interface RemoteOverview {
  /** The upstream's tip commit. */
  latest: CommitInfo | null;
  /** The base branch HEAD is compared with (`main`), if any. */
  base: string | null;
  /** The ref that comparison uses: the base's remote copy (`origin/main`)
   *  when it has one, else the base. */
  baseRef: string | null;
  /** HEAD is the base branch itself. */
  onBase: boolean;
  /** Commits on the base (its remote copy when there is one) not on HEAD. */
  baseBehind: number | null;
  /** Commits on HEAD not on the base. */
  baseAhead: number | null;
  /** When the repo last fetched (unix seconds). */
  lastFetched: number | null;
}

/** A name and email: the repo's git-config identity, or a contributor. */
export interface Person {
  name: string;
  email: string;
}

/** Someone who has committed on this branch, with how many commits. */
export interface Contributor extends Person {
  commits: number;
}

/** A commit on the current branch that isn't on its remote yet, with its
 *  line counts against its first parent. */
export interface UnpushedCommit extends CommitInfo {
  additions: number;
  deletions: number;
}

/** A named remote. */
export interface RemoteInfo {
  name: string;
  url: string;
}

/** One line within a diff hunk. */
export type DiffLineKind = 'context' | 'addition' | 'deletion';

export interface DiffLine {
  kind: DiffLineKind;
  /** Line number in the old file, or null for additions. */
  oldLineno: number | null;
  /** Line number in the new file, or null for deletions. */
  newLineno: number | null;
  content: string;
  /** Whether this changed line is currently staged. Only populated by the
   *  combined diff (`getFileDiffFull`); false elsewhere. */
  staged: boolean;
}

export interface DiffHunk {
  header: string;
  oldStart: number;
  oldLines: number;
  newStart: number;
  newLines: number;
  lines: DiffLine[];
}

/** A file a commit changed: +/− counts, not lines (its diff loads when
 *  opened). */
export interface CommitFile {
  path: string;
  oldPath: string | null;
  status: FileStatus;
  binary: boolean;
  additions: number;
  deletions: number;
}

export interface FileDiff {
  path: string;
  oldPath: string | null;
  status: FileStatus;
  /** True when the diff was suppressed because the file is binary. */
  binary: boolean;
  hunks: DiffHunk[];
  /** The blob each side was read from; null for a side that doesn't exist or
   *  that git hasn't stored (a working-tree file). Absent on PR diffs. The
   *  image viewer loads the two versions by these. */
  oldOid?: string | null;
  newOid?: string | null;
}

// ── Commit graph (M2) ─────────────────────────────────────────────────────────

export type RefKind = 'head' | 'localBranch' | 'remoteBranch' | 'tag';

export interface RefLabel {
  name: string;
  kind: RefKind;
}

export interface GraphCommit {
  oid: string;
  shortOid: string;
  summary: string;
  author: string;
  authorEmail: string;
  timestamp: number;
  parents: string[];
  /** Column (lane) this commit occupies. */
  column: number;
  refs: RefLabel[];
}

export interface GraphEdge {
  fromRow: number;
  fromColumn: number;
  toRow: number;
  toColumn: number;
}

export interface CommitGraph {
  commits: GraphCommit[];
  edges: GraphEdge[];
  columns: number;
}

/** Two branches (or any revisions) compared: `compare` against `base`. */
export interface BranchComparison {
  base: string;
  compare: string;
  ahead: number;
  behind: number;
  /** Commits on `compare` not on `base`, newest first (at most 200). */
  aheadCommits: CommitInfo[];
  /** Commits on `base` not on `compare`, newest first (at most 200). */
  behindCommits: CommitInfo[];
  /** Where the two split; null for unrelated histories. */
  mergeBase: string | null;
  /** The files are what `compare` changed since the split, else tip to tip. */
  sinceSplit: boolean;
  /** The files that differ. */
  files: CommitFile[];
}

// ── Advanced operations (M4) ──────────────────────────────────────────────────

export interface StashEntry {
  index: number;
  message: string;
  oid: string;
}

/** A worktree: the main checkout or a linked one. */
export interface WorktreeInfo {
  /** The linked worktree's name; the main checkout's folder name. */
  name: string;
  path: string;
  locked: boolean;
  lockReason: string | null;
  /** The main checkout (with the .git folder), not a linked one. */
  main: boolean;
  /** The one open in this window. */
  current: boolean;
  /** Its folder is gone; only git's record of it is left. */
  missing: boolean;
  /** The branch checked out there; null when detached or missing. */
  branch: string | null;
  /** Short id of the commit checked out there. */
  head: string | null;
  /** Files with uncommitted changes there; null when unknown. */
  changes: number | null;
}

export interface SubmoduleInfo {
  name: string;
  path: string;
  url: string | null;
  headOid: string | null;
  workdirOid: string | null;
  initialized: boolean;
}

export interface SignatureStatus {
  signed: boolean;
  kind: string | null;
}

export interface SigningConfig {
  signCommits: boolean;
  signingKey: string | null;
  format: string | null;
}

export interface LfsStatus {
  patterns: string[];
}

export interface BisectState {
  inProgress: boolean;
  current: string | null;
  remaining: number;
  firstBad: string | null;
  /** Skipped commits that could be the first bad one instead, newest first. */
  possiblyFirstBad: string[];
}

export type RebaseAction = 'pick' | 'reword' | 'squash' | 'fixup' | 'drop' | 'edit';

export interface RebaseTodo {
  oid: string;
  action: RebaseAction;
  message: string | null;
}

export interface RebaseResult {
  newTip: string;
  rewritten: number;
  /** Stopped on a conflict, waiting for it to be resolved. */
  paused?: RebaseProgress | null;
}

/** Where a rebase paused on a conflict stands. */
export interface RebaseProgress {
  /** The branch being rebased, e.g. `feature/x`. */
  branch: string;
  /** What it's going onto, e.g. `origin/main`. */
  onto: string;
  /** The step that stopped (1-based) of how many. */
  step: number;
  steps: number;
  /** The commit it stopped on: short id and summary. */
  commit: string;
  summary: string;
  /** Stopped to edit that commit (an Edit step), not on a conflict. */
  editing?: boolean;
}

// ── Conflict resolution (M5) ──────────────────────────────────────────────────

export interface ConflictSection {
  /** 'clean' | 'conflict' */
  kind: string;
  /** Lines for a clean section. */
  lines: string[];
  /** Our side of a conflict (current branch). */
  ours: string[];
  /** Their side (incoming). */
  theirs: string[];
  /** Common ancestor (present only with diff3 conflict style). */
  base: string[];
}

export interface ConflictFile {
  path: string;
  sections: ConflictSection[];
  trailingNewline: boolean;
  /** True when markers couldn't be parsed — fall back to the external editor. */
  unparseable: boolean;
  /** A binary file: only one side's whole version can be kept. */
  binary?: boolean;
}

export interface OperationState {
  /** 'clean' | 'merge' | 'cherrypick' | 'revert' | 'rebase' | 'bisect' | 'other' */
  kind: string;
  conflicted: string[];
  /** A rebase paused on a conflict: how far it got. */
  rebase?: RebaseProgress | null;
}

// ── Credentials, accounts & SSH (M6) ──────────────────────────────────────────

export type Provider = 'github' | 'gitlab' | 'bitbucket' | 'generic';
export type AuthType = 'oauth' | 'pat' | 'ssh';

export interface Account {
  id: string;
  provider: Provider;
  host: string;
  username: string;
  displayName: string | null;
  /** Email used as the git author/committer identity when committing as this
   *  account. `null` for accounts linked before emails were captured. */
  email: string | null;
  authType: AuthType;
  createdAt: number;
  /** What kind of account it is, set by the user ("Work", "Personal"). */
  label?: string | null;
}

export interface SshKeyInfo {
  path: string;
  publicKeyPath: string;
  publicKey: string;
  algorithm: string;
  comment: string;
  fingerprint: string;
}

/** A started OAuth device flow (mirrors the Rust `DeviceFlowStarted`): the
 *  code to show the user and the flow's id. The device code and the tokens it
 *  earns stay in Rust. */
export interface DeviceFlowStarted {
  flowId: string;
  userCode: string;
  verificationUri: string;
  verificationUriComplete: string | null;
  expiresIn: number;
  interval: number;
}

/** Authenticated user's identity as reported by the forge, fetched after an
 *  OAuth sign-in (mirrors the Rust `Identity` struct). */
export interface Identity {
  username: string;
  displayName: string | null;
  email: string | null;
}

/** Result of a device-flow poll (mirrors the Rust `PollStatus` enum). */
export type PollResult =
  | { status: 'pending' }
  | { status: 'slowDown' }
  /** Approved: the token is kept in Rust for the account, under the flow id. */
  | { status: 'authorized' }
  | { status: 'failed'; message: string };

// ── Secret detection (M7) ─────────────────────────────────────────────────────

export type Confidence = 'high' | 'medium' | 'low';

export interface SecretFinding {
  ruleId: string;
  ruleName: string;
  confidence: Confidence;
  file: string;
  line: number;
  snippet: string;
}

export interface RuleInfo {
  id: string;
  name: string;
  confidence: Confidence;
}

// ── Forge integration (M8) ────────────────────────────────────────────────────

export interface PullRequest {
  number: number;
  title: string;
  /** 'open' | 'closed' | 'merged' | 'draft' */
  state: string;
  author: string;
  sourceBranch: string;
  targetBranch: string;
  webUrl: string;
  draft: boolean;
  body: string;
  createdAt: string;
  updatedAt: string;
  labels: string[];
  /** Asked to review and haven't yet. */
  requestedReviewers: string[];
  commentCount: number | null;
  /** Conflicts with its target, when the forge says. */
  hasConflicts: boolean | null;
  /** Its branch is in another repository (a fork), when the forge says.
   *  Optional so older fixtures still type-check. */
  fromFork?: boolean | null;
  /** The commit its branch points at, when the forge says. */
  headSha?: string | null;
}

/** One reviewer's latest verdict. */
export interface Review {
  author: string;
  /** 'approved' | 'changes_requested' | 'commented' */
  state: string;
  body: string;
  submittedAt: string;
}

export interface CiCheck {
  name: string;
  /** 'success' | 'failure' | 'pending' | 'skipped' */
  status: string;
  url: string | null;
  /** Why it failed / how far along it is (e.g. a failing test). */
  summary: string | null;
  durationSecs: number | null;
}

/** A resolvable review thread on a PR. */
export interface ReviewThread {
  id: string;
  resolved: boolean;
  path: string | null;
  line: number | null;
  comments: ReviewComment[];
}

/** A preview deployment of the PR's head commit. */
export interface Deployment {
  environment: string;
  url: string;
}

/** Details for one PR beyond its list entry; each part is filled in when the
 *  forge reports it. */
export interface PrDetails {
  additions: number | null;
  deletions: number | null;
  changedFiles: number | null;
  commits: number | null;
  /** Commits on the target the PR doesn't have yet (0 = up to date). */
  behindBy: number | null;
  hasConflicts: boolean | null;
  requiredApprovals: number | null;
  /** Merge methods the repository allows. */
  mergeMethods: MergeMethod[];
  threadsSupported: boolean;
  threads: ReviewThread[];
  deployments: Deployment[];
  /** Whether it merges by itself once checks pass (null: the forge or the
   *  repository doesn't offer it). */
  autoMerge?: boolean | null;
}

/** A review's verdict. */
export type ReviewVerdict = 'approve' | 'requestChanges' | 'comment';

export type PrState = 'open' | 'merged' | 'closed';

/** A CI run: a GitHub Actions workflow run or a GitLab pipeline. */
export interface CiRun {
  id: string;
  number: number | null;
  /** Workflow name ("CI"); GitLab: "Pipeline". */
  name: string;
  /** The commit's headline. */
  title: string;
  status: CiRunStatus;
  branch: string | null;
  sha: string;
  /** What started it: push, pull_request, schedule, … */
  event: string | null;
  actor: string | null;
  url: string | null;
  createdAt: string;
  durationSecs: number | null;
}

export type CiRunStatus = 'success' | 'failure' | 'running' | 'pending' | 'cancelled' | 'skipped';

export interface CiJob {
  id: string;
  name: string;
  /** GitLab's stage; null on GitHub. */
  stage: string | null;
  status: CiRunStatus;
  url: string | null;
  durationSecs: number | null;
  steps: { number: number; name: string; status: CiRunStatus }[];
}

export interface CiStatus {
  /** 'success' | 'failure' | 'pending' | 'none' */
  state: string;
  checks: CiCheck[];
}

export interface ReviewComment {
  id: string;
  author: string;
  body: string;
  path: string | null;
  line: number | null;
  createdAt: string;
  /** Written by the forge itself ("changed this line in version 3 of the diff"). */
  system?: boolean;
}

export type MergeMethod = 'merge' | 'squash' | 'rebase';

// ── Themes ─────────────────────────────────────────────────────────────────────

/** A user theme descriptor (no variables) — what `themes_list` returns. */
export interface ThemeMeta {
  name: string;
  extends: string;
}

/** A complete user theme: its base (`extends`) and CSS variable overrides. */
export interface ThemeData {
  name: string;
  extends: string;
  variables: Record<string, string>;
}

// ── Diff viewer actions (M3) ──────────────────────────────────────────────────

/** Staging actions wired into the diff viewer in the changes view (GitHub
 *  Desktop-style per-line checkboxes). Absent (null) in the read-only history
 *  view. */
export interface DiffViewerActions {
  /** Apply the exact set of staged changed-lines for the file. The viewer sends
   *  the full desired selection; the backend rebuilds the index as HEAD + it.
   *  Return the request's promise so the viewer can hold its optimistic state
   *  until the reloaded diff arrives. */
  setStaged: (_selections: { hunk: number; lines: number[] }[]) => Promise<void> | void;
  /** Discard the given changed-lines, reverting them to HEAD. */
  discardLines: (_selections: { hunk: number; lines: number[] }[]) => void;
}

/** One of your pull requests, from any saved repository (My pull requests). */
export interface MyPullRequest {
  repoPath: string;
  repoName: string;
  /** Yours, or one your review was asked for. */
  role: 'author' | 'reviewer';
  pr: PullRequest;
  /** Its checks (your own pull requests only). */
  ci: CiStatus | null;
}

export interface MyPullRequests {
  items: MyPullRequest[];
  /** Repositories whose pull requests couldn't be read, and why. */
  problems: { repoPath: string; repoName: string; message: string }[];
}

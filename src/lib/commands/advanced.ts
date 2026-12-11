import { invoke } from './invoke';
import type {
  StashInfo,
  FileDiff,
  BisectState,
  CommitInfo,
  ConflictFile,
  LfsStatus,
  OperationState,
  RebaseResult,
  RebaseTodo,
  SignatureStatus,
  SigningConfig,
  StashEntry,
  SubmoduleInfo,
  WorktreeInfo,
} from '$lib/types';

// ── Stash ─────────────────────────────────────────────────────────────────────

export function stashSave(
  path: string,
  message: string | null,
  includeUntracked: boolean,
): Promise<string> {
  return invoke<string>('stash_save', { path, message, includeUntracked });
}

/** What to stash beyond everything (`git stash push -- <paths>`,
 *  `--staged`, `--keep-index`). */
export interface StashOptions {
  /** Only these files; empty or missing = all. */
  paths?: string[];
  /** Only what's staged; unstaged changes stay. */
  stagedOnly?: boolean;
  /** Everything, but what's staged stays staged too. */
  keepIndex?: boolean;
  includeUntracked?: boolean;
}

export function stashSaveWith(
  path: string,
  message: string | null,
  options: StashOptions,
): Promise<string> {
  return invoke<string>('stash_save_with', { path, message, options });
}

export function stashList(path: string): Promise<StashEntry[]> {
  return invoke<StashEntry[]>('stash_list', { path });
}

/** Every stash with what it holds and a dry-run conflict check. */
export function stashOverview(path: string): Promise<StashInfo[]> {
  return invoke<StashInfo[]>('stash_overview', { path });
}

/** One file's change in a stash. */
export function stashFileDiff(path: string, oid: string, file: string): Promise<FileDiff | null> {
  return invoke<FileDiff | null>('stash_file_diff', { path, oid, file });
}

/** Stash current changes, switch to `branch`, restore the stash. */
export function stashSwitchAndRestore(path: string, oid: string, branch: string): Promise<void> {
  return invoke('stash_switch_and_restore', { path, oid, branch });
}

/** Make a new branch from a stash (`git stash branch`). */
export function stashToBranch(path: string, oid: string, name: string): Promise<void> {
  return invoke('stash_to_branch', { path, oid, name });
}

/** Rename a stash. */
export function stashRename(path: string, oid: string, message: string): Promise<void> {
  return invoke('stash_rename', { path, oid, message });
}

/** `oid` names the stash (positions shift); `null` is the newest one. */
export function stashApply(path: string, oid: string | null): Promise<void> {
  return invoke('stash_apply', { path, oid });
}

/** `oid` names the stash (positions shift); `null` is the newest one. */
export function stashPop(path: string, oid: string | null): Promise<void> {
  return invoke('stash_pop', { path, oid });
}

export function stashDrop(path: string, oid: string): Promise<void> {
  return invoke('stash_drop', { path, oid });
}

/** Put a dropped stash back, on top (its notice's Undo). */
export function stashRestore(path: string, oid: string, message: string): Promise<void> {
  return invoke('stash_restore', { path, oid, message });
}

// ── Cherry-pick ─────────────────────────────────────────────────────────────

/** Returns the new commit oid, or null when the cherry-pick hit conflicts. */
export function cherryPick(path: string, oid: string): Promise<string | null> {
  return invoke<string | null>('cherry_pick', { path, oid });
}

/** Check out a commit as a detached HEAD. */
export function checkoutCommit(path: string, oid: string): Promise<void> {
  return invoke('checkout_commit', { path, oid });
}

/** Undo the branch's latest, unpushed commit as if it hadn't been made: its
 *  changes come back staged. Returns its message. */
export function undoLastCommit(path: string, oid: string): Promise<string> {
  return invoke<string>('undo_last_commit', { path, oid });
}

/** What resetting the branch to a commit would do. */
export interface ResetPreview {
  branch: string | null;
  leaving: number;
  leavingPushed: number;
  gaining: number;
  uncommitted: string[];
}

export type ResetMode = 'soft' | 'mixed' | 'hard';

export function resetPreview(path: string, oid: string): Promise<ResetPreview> {
  return invoke<ResetPreview>('reset_preview', { path, oid });
}

/** Move the branch to a commit (git reset --soft / --mixed / --hard). */
export function resetToCommit(path: string, oid: string, mode: ResetMode): Promise<void> {
  return invoke<void>('reset_to_commit', { path, oid, mode });
}

/** Revert a commit: a new commit that reverses it; null on conflicts. */
export function revertCommit(path: string, oid: string): Promise<string | null> {
  return invoke<string | null>('revert_commit', { path, oid });
}

/** Copy a commit onto a branch (without switching to it); null when it
 *  stopped on conflicts (current branch) or was already there. */
export function cherryPickOnto(path: string, oid: string, branch: string): Promise<string | null> {
  return invoke<string | null>('cherry_pick_onto', { path, oid, branch });
}

export interface MovedCommits {
  moved: number;
  branch: string;
  /** The branch was made for them. */
  created: boolean;
}

/** Move unpushed commits off the current branch onto `branch` (made first,
 *  from where they began, when `create`). Nothing changes if it would
 *  conflict or overwrite uncommitted changes. */
export function moveCommits(
  path: string,
  oids: string[],
  branch: string,
  create: boolean,
): Promise<MovedCommits> {
  return invoke<MovedCommits>('move_commits', { path, oids, branch, create });
}

// ── Worktrees ─────────────────────────────────────────────────────────────────

export function listWorktrees(path: string): Promise<WorktreeInfo[]> {
  return invoke<WorktreeInfo[]>('list_worktrees', { path });
}

/** Add a worktree at `worktreePath` with `branch` checked out; `create` makes
 *  the branch first from `base` (HEAD when omitted). A remote branch
 *  (`origin/x`) gets a local copy that tracks it. */
export function addWorktree(
  path: string,
  worktreePath: string,
  branch: string,
  create: boolean,
  base: string | null = null,
): Promise<WorktreeInfo> {
  return invoke<WorktreeInfo>('add_worktree', { path, worktreePath, branch, create, base });
}

/** Remove a linked worktree and its folder; `force` even with uncommitted
 *  changes or a lock. */
export function removeWorktree(path: string, name: string, force = false): Promise<void> {
  return invoke('remove_worktree', { path, name, force });
}

export function setWorktreeLocked(
  path: string,
  name: string,
  locked: boolean,
  reason: string | null = null,
): Promise<void> {
  return invoke('set_worktree_locked', { path, name, locked, reason });
}

// ── Submodules ────────────────────────────────────────────────────────────────

export function listSubmodules(path: string): Promise<SubmoduleInfo[]> {
  return invoke<SubmoduleInfo[]>('list_submodules', { path });
}

export function addSubmodule(path: string, url: string, subPath: string): Promise<SubmoduleInfo> {
  return invoke<SubmoduleInfo>('add_submodule', { path, url, subPath });
}

export function initSubmodule(path: string, name: string): Promise<void> {
  return invoke('init_submodule', { path, name });
}

export function updateSubmodule(path: string, name: string): Promise<void> {
  return invoke('update_submodule', { path, name });
}

// ── Signing ───────────────────────────────────────────────────────────────────

export function getSignatureStatus(path: string, oid: string): Promise<SignatureStatus> {
  return invoke<SignatureStatus>('get_signature_status', { path, oid });
}

export function getSigningConfig(path: string): Promise<SigningConfig> {
  return invoke<SigningConfig>('get_signing_config', { path });
}

export function setSigningConfig(
  path: string,
  signCommits: boolean,
  signingKey: string | null,
  format: string | null,
): Promise<void> {
  return invoke('set_signing_config', { path, signCommits, signingKey, format });
}

// ── LFS ───────────────────────────────────────────────────────────────────────

export function lfsStatus(path: string): Promise<LfsStatus> {
  return invoke<LfsStatus>('lfs_status', { path });
}

export function lfsTrack(path: string, pattern: string): Promise<void> {
  return invoke('lfs_track', { path, pattern });
}

export function lfsUntrack(path: string, pattern: string): Promise<void> {
  return invoke('lfs_untrack', { path, pattern });
}

export function lfsPull(path: string): Promise<void> {
  return invoke('lfs_pull', { path });
}

// ── Interactive rebase ────────────────────────────────────────────────────────

export function rebaseTodo(path: string, base: string): Promise<CommitInfo[]> {
  return invoke<CommitInfo[]>('rebase_todo', { path, base });
}

export function runRebase(path: string, base: string, todos: RebaseTodo[]): Promise<RebaseResult> {
  return invoke<RebaseResult>('run_rebase', { path, base, todos });
}

// ── Bisect ────────────────────────────────────────────────────────────────────

export function bisectStart(path: string, good: string, bad: string): Promise<BisectState> {
  return invoke<BisectState>('bisect_start', { path, good, bad });
}

export function bisectMark(path: string, status: 'good' | 'bad' | 'skip'): Promise<BisectState> {
  return invoke<BisectState>('bisect_mark', { path, status });
}

export function bisectReset(path: string): Promise<void> {
  return invoke('bisect_reset', { path });
}

export function bisectState(path: string): Promise<BisectState> {
  return invoke<BisectState>('bisect_state', { path });
}

// ── Conflict resolution ───────────────────────────────────────────────────────

export function operationState(path: string): Promise<OperationState> {
  return invoke<OperationState>('operation_state', { path });
}

export function getConflict(path: string, file: string): Promise<ConflictFile> {
  return invoke<ConflictFile>('get_conflict', { path, file });
}

export function resolveConflict(path: string, file: string, resolved: string): Promise<void> {
  return invoke('resolve_conflict', { path, file, resolved });
}

export function markResolved(path: string, file: string): Promise<void> {
  return invoke('mark_resolved', { path, file });
}

/** Resolve a conflicted file by keeping one side's whole version (binary too). */
export function takeConflictSide(
  path: string,
  file: string,
  side: 'ours' | 'theirs',
): Promise<void> {
  return invoke('take_conflict_side', { path, file, side });
}

export function continueOperation(path: string): Promise<string> {
  return invoke<string>('continue_operation', { path });
}

export function abortOperation(path: string): Promise<void> {
  return invoke('abort_operation', { path });
}

/** Open a working-tree file in `app` (a name or path), or the OS default for
 *  its type when `app` is omitted. */
export function openInExternalEditor(
  path: string,
  file: string,
  app: string | null = null,
): Promise<void> {
  return invoke('open_in_external_editor', { path, file, app });
}

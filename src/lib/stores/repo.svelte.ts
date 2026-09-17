import type {
  AppError,
  BranchInfo,
  CommitGraph,
  CommitInfo,
  FileDiff,
  RemoteInfo,
  RepoStatus,
} from '$lib/types';
import * as git from '$lib/commands/git';

/** A selected file in the changes view, plus which side (staged/unstaged). */
export interface Selection {
  file: string;
  staged: boolean;
}

/** Center-panel mode. */
export type ViewMode = 'changes' | 'history';

/** The currently-inspected commit in the history view. */
export interface CommitDetail {
  info: CommitInfo;
  diffs: FileDiff[];
}

function errorMessage(e: unknown): string {
  if (e && typeof e === 'object' && 'message' in e) {
    return String((e as AppError).message);
  }
  return String(e);
}

/**
 * Per-tab repository state. One instance per open repo, keyed by path — never a
 * global singleton, so multiple repos stay isolated (see plan §8).
 */
export class RepoStore {
  readonly path: string;

  status = $state<RepoStatus | null>(null);
  branches = $state<BranchInfo[]>([]);
  remotes = $state<RemoteInfo[]>([]);
  selection = $state<Selection | null>(null);
  diff = $state<FileDiff | null>(null);

  loading = $state(false);
  busy = $state(false);
  error = $state<string | null>(null);

  // Diff rendering preference (persisted app-wide by the UI layer).
  diffView = $state<'unified' | 'split'>('unified');

  // History view state.
  view = $state<ViewMode>('changes');
  graph = $state<CommitGraph | null>(null);
  graphLoading = $state(false);
  selectedCommit = $state<string | null>(null);
  commitDetail = $state<CommitDetail | null>(null);

  constructor(path: string) {
    this.path = path;
  }

  get currentBranch(): string | null {
    return this.status?.branch ?? null;
  }

  /** Switch the center panel between changes and history. Loads the graph
   *  lazily the first time history is shown. */
  async setView(mode: ViewMode): Promise<void> {
    this.view = mode;
    if (mode === 'history' && this.graph === null && !this.graphLoading) {
      await this.loadGraph();
    }
  }

  async loadGraph(): Promise<void> {
    this.graphLoading = true;
    try {
      this.graph = await git.getCommitGraph(this.path);
    } catch (e) {
      this.error = errorMessage(e);
    } finally {
      this.graphLoading = false;
    }
  }

  /** Select a commit in the history view and load its full diff. */
  async selectCommit(oid: string): Promise<void> {
    this.selectedCommit = oid;
    try {
      const [info, diffs] = await Promise.all([
        git.getCommit(this.path, oid),
        git.getCommitDiff(this.path, oid),
      ]);
      this.commitDetail = { info, diffs };
    } catch (e) {
      this.error = errorMessage(e);
      this.commitDetail = null;
    }
  }

  /** Load status, branches and remotes together. */
  async refresh(): Promise<void> {
    this.loading = true;
    this.error = null;
    try {
      const [status, branches, remotes] = await Promise.all([
        git.getStatus(this.path),
        git.listBranches(this.path),
        git.listRemotes(this.path),
      ]);
      this.status = status;
      this.branches = branches;
      this.remotes = remotes;
      // If the selected file no longer has changes, reload/clear its diff.
      if (this.selection) await this.reloadDiff();
      // Keep the graph fresh when the history view is active/loaded.
      if (this.graph !== null) await this.loadGraph();
    } catch (e) {
      this.error = errorMessage(e);
    } finally {
      this.loading = false;
    }
  }

  /** Select a file and load its diff (staged or unstaged side). */
  async select(file: string, staged: boolean): Promise<void> {
    this.selection = { file, staged };
    await this.reloadDiff();
  }

  clearSelection(): void {
    this.selection = null;
    this.diff = null;
  }

  private async reloadDiff(): Promise<void> {
    if (!this.selection) {
      this.diff = null;
      return;
    }
    try {
      this.diff = await git.getFileDiff(this.path, this.selection.file, this.selection.staged);
    } catch {
      // The file may no longer differ (e.g. after staging the last hunk).
      this.diff = null;
    }
  }

  private async mutate(fn: () => Promise<void>): Promise<void> {
    this.busy = true;
    this.error = null;
    try {
      await fn();
      await this.refresh();
    } catch (e) {
      this.error = errorMessage(e);
      throw e;
    } finally {
      this.busy = false;
    }
  }

  stage(file: string): Promise<void> {
    return this.mutate(() => git.stageFile(this.path, file));
  }

  unstage(file: string): Promise<void> {
    return this.mutate(() => git.unstageFile(this.path, file));
  }

  discard(file: string): Promise<void> {
    return this.mutate(() => git.discardChanges(this.path, file));
  }

  stageHunk(file: string, hunk: number): Promise<void> {
    return this.mutate(() => git.stageHunk(this.path, file, hunk));
  }

  unstageHunk(file: string, hunk: number): Promise<void> {
    return this.mutate(() => git.unstageHunk(this.path, file, hunk));
  }

  discardHunk(file: string, hunk: number): Promise<void> {
    return this.mutate(() => git.discardHunk(this.path, file, hunk));
  }

  stageLines(file: string, hunk: number, lines: number[]): Promise<void> {
    return this.mutate(() => git.stageLines(this.path, file, hunk, lines));
  }

  unstageLines(file: string, hunk: number, lines: number[]): Promise<void> {
    return this.mutate(() => git.unstageLines(this.path, file, hunk, lines));
  }

  discardLines(file: string, hunk: number, lines: number[]): Promise<void> {
    return this.mutate(() => git.discardLines(this.path, file, hunk, lines));
  }

  async commit(message: string): Promise<void> {
    await this.mutate(async () => {
      await git.createCommit(this.path, message);
    });
  }

  async checkout(name: string): Promise<void> {
    await this.mutate(async () => {
      await git.checkoutBranch(this.path, name);
      this.clearSelection();
    });
  }

  async createBranch(name: string, checkout = true): Promise<void> {
    await this.mutate(async () => {
      await git.createBranch(this.path, name);
      if (checkout) await git.checkoutBranch(this.path, name);
    });
  }

  fetch(remote = 'origin'): Promise<void> {
    return this.mutate(() => git.fetch(this.path, remote));
  }

  async pull(remote = 'origin'): Promise<git.PullOutcome> {
    let outcome: git.PullOutcome = 'upToDate';
    await this.mutate(async () => {
      outcome = await git.pull(this.path, remote);
    });
    return outcome;
  }

  push(remote = 'origin'): Promise<void> {
    return this.mutate(() => git.push(this.path, remote));
  }
}

// ── Registry of per-tab stores ────────────────────────────────────────────────

const stores = new Map<string, RepoStore>();

/** Get (or lazily create) the store for a repo path. */
export function useRepo(path: string): RepoStore {
  let store = stores.get(path);
  if (!store) {
    store = new RepoStore(path);
    stores.set(path, store);
  }
  return store;
}

/** Drop a repo's store when its tab closes. */
export function disposeRepo(path: string): void {
  stores.delete(path);
}

/** Refresh an already-open repo's store (no-op if not open). Used by the
 *  file-watcher `repo-changed` event so background changes update the tab. */
export function refreshRepoIfOpen(path: string): void {
  const store = stores.get(path);
  if (store && !store.loading) store.refresh();
}

/** Test-only: clear all cached stores. */
export function __resetRepoStores(): void {
  stores.clear();
}

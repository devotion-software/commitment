import type { AppError, BranchInfo, FileDiff, RemoteInfo, RepoStatus } from '$lib/types';
import * as git from '$lib/commands/git';

/** A selected file in the changes view, plus which side (staged/unstaged). */
export interface Selection {
  file: string;
  staged: boolean;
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

  constructor(path: string) {
    this.path = path;
  }

  get currentBranch(): string | null {
    return this.status?.branch ?? null;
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

/** Test-only: clear all cached stores. */
export function __resetRepoStores(): void {
  stores.clear();
}

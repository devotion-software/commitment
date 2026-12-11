import { describeError } from '$lib/errors';
import type { RepoStore } from './repo.svelte';
import type { BranchComparison, FileDiff } from '$lib/types';
import * as git from '$lib/commands/git';

function errorMessage(e: unknown): string {
  return describeError(e).message;
}

/**
 * The Compare view's state: what's compared against what, the result, and
 * the file diffs opened so far. Owned by its RepoStore (`repo.compare`).
 */
export class ComparisonStore {
  readonly repo: RepoStore;

  constructor(repo: RepoStore) {
    this.repo = repo;
  }

  /** What the Compare view shows: `compare` against `base`. Null when shut. */
  comparing = $state.raw<{ base: string; compare: string; sinceSplit: boolean } | null>(null);
  /** Its result, once loaded (null while loading or on failure). */
  comparison = $state.raw<BranchComparison | null>(null);
  comparisonError = $state<string | null>(null);
  /** Diffs of the comparison's files, by path, as they're opened. */
  comparisonDiffs = $state.raw<Record<string, FileDiff | 'error'>>({});

  /** Open the Compare view on `compare` against `base` (or change what it
   *  compares). */
  async openComparison(base: string, compare: string, sinceSplit = true): Promise<void> {
    const want = { base, compare, sinceSplit };
    this.comparing = want;
    this.comparison = null;
    this.comparisonError = null;
    this.comparisonDiffs = {};
    try {
      const result = await git.compareBranches(this.repo.path, base, compare, sinceSplit);
      if (this.comparing === want) this.comparison = result;
    } catch (e) {
      if (this.comparing === want) this.comparisonError = errorMessage(e);
    }
  }

  /** What comparing the branch you're on means: a feature branch against
   *  main (its remote copy when it has one); main itself — or a branch with
   *  no main to compare with — against its own remote copy, when they differ,
   *  so its unpushed commits (and any it hasn't pulled) show. Null when
   *  there's nothing to compare. */
  get currentComparison(): { base: string; compare: string } | null {
    const st = this.repo.status;
    const branch = st?.detached ? null : st?.branch;
    if (!branch) return null;
    const ov = this.repo.remoteOverview;
    if (ov?.baseRef && !ov.onBase) return { base: ov.baseRef, compare: branch };
    if (st?.upstream && (st.ahead > 0 || st.behind > 0))
      return { base: st.upstream, compare: branch };
    return null;
  }

  /** Compare `branch` against the current HEAD (HEAD is the base). */
  compareWith(branch: string): Promise<void> {
    return this.openComparison('HEAD', branch);
  }

  /** Load one of the comparison's file diffs (once). */
  async loadComparisonDiff(file: string): Promise<void> {
    const c = this.comparing;
    if (!c || this.comparisonDiffs[file]) return;
    let diff: FileDiff | 'error';
    try {
      diff = await git.compareFileDiff(this.repo.path, c.base, c.compare, c.sinceSplit, file);
    } catch {
      diff = 'error';
    }
    if (this.comparing === c) this.comparisonDiffs = { ...this.comparisonDiffs, [file]: diff };
  }

  closeComparison(): void {
    this.comparing = null;
    this.comparison = null;
    this.comparisonError = null;
    this.comparisonDiffs = {};
  }
}

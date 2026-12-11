import { describeError } from '$lib/errors';
import type { RepoStore, CommitDetail } from './repo.svelte';
import type { CommitGraph, FileDiff } from '$lib/types';
import * as git from '$lib/commands/git';
import * as adv from '$lib/commands/advanced';

/** History loads commits a page at a time, up to the backend's cap. */
const GRAPH_PAGE = 500;
const GRAPH_MAX = 20_000;

/**
 * The History view's state: the commit graph (a page at a time), its filter
 * chips and file filter, the selected commit with its files and diffs, and
 * the commit Changes peeks at. Owned by its RepoStore (`repo.history`), which
 * reloads the graph on refresh.
 */
export class HistoryStore {
  readonly repo: RepoStore;

  constructor(repo: RepoStore) {
    this.repo = repo;
  }

  graph = $state.raw<CommitGraph | null>(null);
  graphLoading = $state(false);
  /** Why the last graph load failed (shown in History with Try again); the
   *  graph isn't loaded again by itself until the repo changes or a retry. */
  graphError = $state<string | null>(null);
  selectedCommit = $state<string | null>(null);
  commitDetail = $state.raw<CommitDetail | null>(null);

  /** History's filter chips (SPEC §4): this branch + main (default), every
   *  branch, or only my commits (across every branch). */
  historyFilter = $state<'branch' | 'all' | 'mine'>('branch');

  /** History narrowed to the commits that changed one file. */
  fileHistory = $state<{ path: string; oids: Set<string> } | null>(null);

  async showFileHistory(file: string): Promise<void> {
    try {
      const oids = await git.fileHistory(this.repo.path, file);
      this.fileHistory = { path: file, oids: new Set(oids) };
      // Commits on other branches can't have touched HEAD's file history, but
      // the whole history makes sure older ones are loaded.
      if (this.historyFilter !== 'all') await this.setHistoryFilter('all');
    } catch (e) {
      this.repo.fail(e, () => this.showFileHistory(file));
    }
  }

  clearFileHistory(): void {
    this.fileHistory = null;
  }

  setHistoryFilter(filter: 'branch' | 'all' | 'mine'): Promise<void> {
    const reload = (filter === 'branch') !== (this.historyFilter === 'branch');
    this.historyFilter = filter;
    return reload ? this.loadGraph() : Promise.resolve();
  }

  private graphRequest = 0;

  /** How many commits History loads; "Load more" adds a page. (The walk is
   *  lazy, so a page costs about its own size, wherever it starts.) */
  graphLimit = $state(GRAPH_PAGE);

  /** The last load filled the limit, so there may be older commits. */
  get hasMoreHistory(): boolean {
    const n = this.graph?.commits.length ?? 0;
    return n > 0 && n >= this.graphLimit && this.graphLimit < GRAPH_MAX;
  }

  /** History's "Load more": the next page of older commits. */
  async loadMoreHistory(): Promise<void> {
    if (!this.hasMoreHistory || this.graphLoading) return;
    this.graphLimit = Math.min(GRAPH_MAX, this.graphLimit + GRAPH_PAGE);
    await this.loadGraph();
  }

  /** What the loaded graph was drawn from: every branch's tip, the limit and
   *  the filter. A refresh that finds the same skips reloading it. */
  /** @internal */
  graphSig: string | null = null;
  /** Set by an action of ours (which may add a tag, say), so the next
   *  refresh reloads the graph whatever the tips. */
  /** @internal */
  graphDirty = false;

  /** @internal */
  graphSignature(): string | null {
    // A detached HEAD can move without any branch moving.
    if (this.repo.status?.detached) return null;
    return JSON.stringify([
      this.graphLimit,
      this.historyFilter,
      this.repo.branches.map((b) => [b.name, b.targetOid, b.isHead]),
      this.repo.stashes.map((s) => s.oid),
    ]);
  }

  async loadGraph(): Promise<void> {
    // Only the latest request lands (a filter change can overtake a refresh).
    const n = ++this.graphRequest;
    this.graphLoading = true;
    const sig = this.graphSignature();
    try {
      const graph = await git.getCommitGraph(
        this.repo.path,
        this.graphLimit,
        this.historyFilter === 'branch' ? 'branch' : 'all',
      );
      if (n === this.graphRequest) {
        this.graph = graph;
        this.graphSig = sig;
        this.graphError = null;
      }
    } catch (e) {
      if (n === this.graphRequest) {
        this.graphError = describeError(e).message;
        this.repo.fail(e, () => this.loadGraph());
      }
    } finally {
      if (n === this.graphRequest) this.graphLoading = false;
    }
  }

  /** A local commit picked on the Changes page, shown in its right panel
   *  (in place of a file's diff) without going to History. */
  changesCommit = $state<string | null>(null);
  /** The file the Changes commit panel is on (for Open / File history). */
  changesCommitFile = $state<string | null>(null);

  /** Show `oid` in the Changes page's panel, loading it like History does. */
  async peekCommit(oid: string): Promise<void> {
    this.changesCommit = oid;
    if (this.selectedCommit === oid && this.commitDetail?.info.oid === oid) return;
    await this.selectCommit(oid);
  }

  /** Diffs of the selected commit's files, by path, as they're opened. */
  commitFileDiffs = $state.raw<Record<string, FileDiff | 'error'>>({});

  /** Select a commit in the history view and load its file list. */
  async selectCommit(oid: string): Promise<void> {
    this.selectedCommit = oid;
    try {
      const [info, files, signature] = await Promise.all([
        git.getCommit(this.repo.path, oid),
        git.getCommitFiles(this.repo.path, oid),
        adv.getSignatureStatus(this.repo.path, oid).catch(() => null),
      ]);
      // Arrowing on through History can overtake a slow commit.
      if (this.selectedCommit !== oid) return;
      this.commitFileDiffs = {};
      this.commitDetail = { info, files, signature };
    } catch (e) {
      if (this.selectedCommit !== oid) return;
      this.repo.fail(e, () => this.selectCommit(oid));
      this.commitDetail = null;
    }
  }

  /** A commit being brought into History from elsewhere (the palette's
   *  search): History doesn't pick the newest one meanwhile. */
  revealing = $state<string | null>(null);
  /** Bumped once a revealed commit is selected, for History to scroll to it. */
  revealed = $state(0);

  /** Show commit `oid` in History, however old: older pages load until it's
   *  there (on another branch, the All branches filter is turned on). */
  async revealCommit(oid: string): Promise<void> {
    this.revealing = oid;
    try {
      // Filters that would hide it.
      if (this.fileHistory) this.clearFileHistory();
      if (this.historyFilter === 'mine') this.historyFilter = 'all';
      await this.repo.setView('history');
      if (!this.graph && !this.graphLoading) await this.loadGraph();
      const listed = () => !!this.graph?.commits.some((c) => c.oid === oid);
      const loadUntilListed = async () => {
        while (!listed() && this.hasMoreHistory && !this.graphError) {
          await this.loadMoreHistory();
        }
      };
      await loadUntilListed();
      if (!listed() && this.historyFilter === 'branch') {
        await this.setHistoryFilter('all');
        await loadUntilListed();
      }
      await this.selectCommit(oid);
      this.revealed++;
    } finally {
      if (this.revealing === oid) this.revealing = null;
    }
  }

  /** Load one of the selected commit's files' diff (once). */
  async loadCommitFileDiff(file: string): Promise<void> {
    const oid = this.selectedCommit;
    if (!oid || this.commitFileDiffs[file]) return;
    let diff: FileDiff | 'error';
    try {
      diff = await git.getCommitFileDiff(this.repo.path, oid, file);
    } catch {
      diff = 'error';
    }
    if (this.selectedCommit === oid)
      this.commitFileDiffs = { ...this.commitFileDiffs, [file]: diff };
  }
}

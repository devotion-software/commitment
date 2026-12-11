import { describeError, type FriendlyError } from '$lib/errors';
import type {
  AppError,
  BisectState,
  BranchComparison,
  BranchInfo,
  CommitFile,
  CommitGraph,
  CommitInfo,
  ConflictFile,
  FileDiff,
  OperationState,
  RebaseResult,
  RebaseTodo,
  RemoteInfo,
  CiStatus,
  PullRequest,
  RepoStatus,
  PrDetails,
  Review,
  ReviewComment,
  SecretFinding,
  SigningConfig,
  StashEntry,
  SubmoduleInfo,
  WorktreeInfo,
} from '$lib/types';
import * as git from '$lib/commands/git';
import * as adv from '$lib/commands/advanced';
import * as secrets from '$lib/commands/secrets';
import * as forge from '$lib/commands/forge';
import * as notify from '$lib/commands/notifications';
import { usePreferences } from '$lib/stores/preferences.svelte';
import { useOpenWith } from '$lib/stores/openWith.svelte';
import { getSetting, setSetting } from '$lib/commands/config';
import { watchFailure } from '$lib/commands/repo';
import { listen } from '@tauri-apps/api/event';
import { getCommitDraft, setCommitDraft } from '$lib/stores/commitDrafts';

const NO_BISECT: BisectState = {
  inProgress: false,
  current: null,
  remaining: 0,
  firstBad: null,
  possiblyFirstBad: [],
};

const CLEAN_OP: OperationState = { kind: 'clean', conflicted: [] };

/** Branches pinned to the top of their list out of the box (until the user
 *  explicitly unpins them). Local main/master only. */
function isDefaultPinned(b: BranchInfo): boolean {
  return !b.isRemote && (b.shorthand === 'main' || b.shorthand === 'master');
}

/** A selected file in the changes view, plus which side (staged/unstaged). */
export interface Selection {
  file: string;
  staged: boolean;
}

/** The views in the sidebar (C H B S P). */
export type ViewMode = 'changes' | 'history' | 'branches' | 'stashes' | 'prs' | 'checks';

/** The Changes view's section cards (SPEC §3.1). */
export type ChangesSection = 'changed' | 'staged' | 'committed' | 'remote';

/** The currently-inspected commit in the history view. */
export interface CommitDetail {
  info: CommitInfo;
  /** The files it changed (each one's diff loads when opened). */
  files: CommitFile[];
  signature: import('$lib/types').SignatureStatus | null;
}

/** How long a pull request's cached details count as fresh. */
const PR_FRESH_MS = 30_000;
/** Pull requests whose details (diff included) are kept to show again at once. */
export const PR_CACHE_MAX = 12;

function errorMessage(e: unknown): string {
  return describeError(e).message;
}

/**
 * Per-tab repository state. One instance per open repo, keyed by path — never a
 * global singleton, so multiple repos stay isolated (see plan §8).
 */
/** History loads commits a page at a time, up to the backend's cap. */
const GRAPH_PAGE = 500;
const GRAPH_MAX = 20_000;

/** `all`: everything; `files`: a working-tree / index change only. */
export type RefreshScope = 'all' | 'files';

export class RepoStore {
  readonly path: string;

  status = $state.raw<RepoStatus | null>(null);
  branches = $state.raw<BranchInfo[]>([]);
  remotes = $state<RemoteInfo[]>([]);

  // Pinned branches float to the top of their list. Keyed by full ref name so a
  // local branch and its remote-tracking namesake pin independently. main/master
  // are pinned by default; `unpinnedDefaults` records defaults turned off.
  pinnedBranches = $state<Set<string>>(new Set());
  unpinnedDefaults = $state<Set<string>>(new Set());
  private pinnedLoaded = false;
  selection = $state<Selection | null>(null);
  diff = $state.raw<FileDiff | null>(null);

  loading = $state(false);
  busy = $state(false);
  error = $state<string | null>(null);

  /** Unified or split diffs: the app-wide setting (Settings › Diff & editor,
   *  or ⌘⇧D), the same in every repository. */
  get diffView(): 'unified' | 'split' {
    return usePreferences().current.defaultDiffView;
  }
  set diffView(v: 'unified' | 'split') {
    void usePreferences().set('defaultDiffView', v);
  }

  /** Sections the user opened or closed by hand, overriding the automatic
   *  open-when-there's-something-to-do rule (SPEC §3.2). Cleared by the next
   *  state-changing action, which hands the sections back to auto. */
  sectionOverrides = $state<Partial<Record<ChangesSection, boolean>>>({});

  /** Hand every Changes section back to the automatic open/closed rule. */
  resetSections(): void {
    if (Object.keys(this.sectionOverrides).length) this.sectionOverrides = {};
  }

  // History view state.
  view = $state<ViewMode>('changes');
  graph = $state.raw<CommitGraph | null>(null);
  graphLoading = $state(false);
  /** Why the last graph load failed (shown in History with Try again); the
   *  graph isn't loaded again by itself until the repo changes or a retry. */
  graphError = $state<string | null>(null);
  selectedCommit = $state<string | null>(null);
  commitDetail = $state.raw<CommitDetail | null>(null);

  // Stash state.
  stashes = $state.raw<StashEntry[]>([]);

  // Advanced-operation state (worktrees, submodules, LFS, signing, bisect).
  worktrees = $state<WorktreeInfo[]>([]);
  submodules = $state<SubmoduleInfo[]>([]);
  lfsPatterns = $state<string[]>([]);
  signing = $state<SigningConfig | null>(null);
  bisect = $state<BisectState>(NO_BISECT);

  // Dialog visibility (owned here so the palette can open them too).
  settingsOpen = $state(false);
  bisectDialogOpen = $state(false);
  addRemoteOpen = $state(false);
  /** The header's branch picker popover (also opened by keybinding). */
  branchPickerOpen = $state(false);
  /** A commit request from the keymap or menu (⌘⏎ commits what's staged;
   *  ⌘⇧⏎ stages everything first), carried out by the commit composer. */
  commitRequest = $state<{ mode: 'staged' | 'all'; n: number } | null>(null);
  /** Bumped when the saved commit draft changes outside the commit box, so
   *  the box re-reads it. */
  draftVersion = $state(0);
  /** Per-branch stats for the full-size branch view; null until that view
   *  first asks for them, then kept fresh on every refresh. */
  branchStats = $state.raw<import('$lib/types').BranchStats[] | null>(null);

  // Conflict-resolution state.
  operation = $state<OperationState>(CLEAN_OP);
  activeConflict = $state<ConflictFile | null>(null);

  // Pre-commit secret findings awaiting user confirmation.
  secretFindings = $state<SecretFinding[]>([]);
  /**
   * The latest failure, as an event: `n` grows with each one, so the same
   * error twice still shows twice. `retry` repeats what failed, when that's
   * safe to offer.
   */
  errorEvent = $state<{ n: number; error: FriendlyError; retry: (() => unknown) | null } | null>(
    null,
  );
  #errorSeq = 0;

  /** Record a failure: `error` for code that reads it, and an event to show. */
  fail(e: unknown, retry: (() => unknown) | null = null): void {
    this.error = errorMessage(e);
    this.errorEvent = { n: ++this.#errorSeq, error: describeError(e), retry };
  }

  /** A git hook that stopped the last commit, and what it printed. */
  hookFailure = $state<{ hook: string; message: string; output: string } | null>(null);

  // Id of the linked account chosen to author commits in this repo; null uses
  // the repo's git-config `user.name`/`user.email`.
  commitAuthorId = $state<string | null>(null);
  /** Keep the chosen commit account for this repo across restarts. */
  rememberAuthor = $state(true);
  /** The commit composer's account menu is open (⌘U). */
  accountMenuOpen = $state(false);
  /** The repo's git-config identity: who a commit is authored as when no
   *  account is chosen. */
  identity = $state<import('$lib/types').Person | null>(null);
  /** The identity has been read (so `identity: null` means none is set). */
  identityChecked = $state(false);

  /** Choose the account to commit as (null: the git-config identity),
   *  remembered for this repo unless that's turned off. */
  setCommitAuthor(id: string | null): void {
    this.commitAuthorId = id;
    this.#saveAuthor();
  }

  setRememberAuthor(on: boolean): void {
    this.rememberAuthor = on;
    this.#saveAuthor();
  }

  #authorKey(): string {
    return `commitment_commit_author:${this.path}`;
  }

  /** Tell the backend which account this repo uses (its forge requests and
   *  HTTPS sign-in, when several are linked for the host). */
  #shareAuthor(): void {
    const id = this.rememberAuthor ? (this.commitAuthorId ?? '') : '';
    void setSetting(`repo_account:${this.path}`, id).catch(() => {});
  }

  #saveAuthor(): void {
    this.#shareAuthor();
    try {
      if (this.rememberAuthor) {
        localStorage.setItem(this.#authorKey(), JSON.stringify({ id: this.commitAuthorId }));
      } else {
        localStorage.setItem(this.#authorKey(), JSON.stringify({ remember: false }));
      }
    } catch {
      // Storage unavailable — the choice still applies this session.
    }
  }

  #loadAuthor(): void {
    try {
      const saved = JSON.parse(localStorage.getItem(this.#authorKey()) ?? 'null') as {
        id?: string | null;
        remember?: boolean;
      } | null;
      if (!saved) return;
      this.rememberAuthor = saved.remember !== false;
      if (this.rememberAuthor) this.commitAuthorId = saved.id ?? null;
      // Choices saved before the backend read them.
      if (this.commitAuthorId) this.#shareAuthor();
    } catch {
      // Corrupt storage → defaults.
    }
  }

  // Forge (PR/MR/CI) state.
  hasForge = $state(false);
  pullRequests = $state.raw<PullRequest[]>([]);
  prLoading = $state(false);
  selectedPr = $state<PullRequest | null>(null);
  prComments = $state<ReviewComment[]>([]);
  prCiStatus = $state<CiStatus | null>(null);
  prReviews = $state<Review[]>([]);
  prDetails = $state<PrDetails | null>(null);
  /** Merged / closed PRs, fetched when their chip is first chosen. */
  prOther = $state<Record<'merged' | 'closed', PullRequest[] | null>>({
    merged: null,
    closed: null,
  });
  /** Where the next page of each starts (null: no more). */
  prOtherNext = $state<Record<'merged' | 'closed', string | null>>({
    merged: null,
    closed: null,
  });
  /** The search each was loaded for. */
  prOtherQuery = $state<Record<'merged' | 'closed', string>>({ merged: '', closed: '' });
  prOtherMoreLoading = $state<Record<'merged' | 'closed', boolean>>({
    merged: false,
    closed: false,
  });
  #prOtherToken: Record<'merged' | 'closed', number> = { merged: 0, closed: 0 };
  /** Merged and closed lists to fetch again when next shown (a sync ran). */
  #prOtherStale: Record<'merged' | 'closed', boolean> = { merged: false, closed: false };
  /** Checks and size per row, fetched in the background after the list. */
  prRowInfo = $state<Record<number, { ci: CiStatus | null; details: PrDetails | null }>>({});
  /** A pull request to select once the Pull requests view has it (set when
   *  one is opened from My pull requests). */
  prToSelect = $state<number | null>(null);
  /** When the PR list was last fetched (epoch seconds). */
  prSyncedAt = $state<number | null>(null);
  prDiffs = $state.raw<FileDiff[]>([]);
  prDiffLoading = $state(false);
  prSelectedFile = $state<string | null>(null);

  get inConflict(): boolean {
    return this.operation.conflicted.length > 0;
  }

  /** A rebase stopped on a conflict: resolving shows until it's continued or
   *  aborted, even once every file is resolved. */
  get rebasePaused(): boolean {
    return !!this.operation.rebase;
  }

  /** Conflicts to resolve, or a paused rebase to finish: the conflict view. */
  get resolving(): boolean {
    return this.inConflict || this.rebasePaused;
  }

  constructor(path: string) {
    this.path = path;
    // Seed per-repo view state from the user's app-wide defaults (preferences
    // are loaded at startup before any repo is opened).
    const prefs = usePreferences().current;
    this.view = prefs.defaultView;
    this.#loadAuthor();
  }

  /** Files with changes, staged or not (a partly staged file counts once). */
  get changedFileCount(): number {
    const s = this.status;
    if (!s) return 0;
    return new Set([...s.staged, ...s.unstaged].map((e) => e.path)).size;
  }

  /** Changes has no files to diff (status loaded, nothing changed or
   *  staged): its diff panel stays out of the way. */
  get nothingToDiff(): boolean {
    return !!this.status && this.changedFileCount === 0;
  }

  get currentBranch(): string | null {
    return this.status?.branch ?? null;
  }

  /** Whether a branch is pinned to the top of its list. main/master are pinned
   *  by default until the user explicitly unpins them. */
  isPinned(b: BranchInfo): boolean {
    if (this.pinnedBranches.has(b.name)) return true;
    return isDefaultPinned(b) && !this.unpinnedDefaults.has(b.name);
  }

  /** Pin or unpin a branch, then persist the change for this repo. */
  async togglePin(b: BranchInfo): Promise<void> {
    if (this.isPinned(b)) {
      this.pinnedBranches.delete(b.name);
      if (isDefaultPinned(b)) this.unpinnedDefaults.add(b.name);
    } else {
      this.pinnedBranches.add(b.name);
      this.unpinnedDefaults.delete(b.name);
    }
    // Reassign so the derived branch ordering re-runs (Set mutation alone isn't
    // tracked).
    this.pinnedBranches = new Set(this.pinnedBranches);
    this.unpinnedDefaults = new Set(this.unpinnedDefaults);
    await this.persistPinned();
  }

  private pinKey(): string {
    return `pinnedBranches:${this.path}`;
  }

  /** Load this repo's pinned-branch selection (once per session). */
  async loadPinnedBranches(): Promise<void> {
    if (this.pinnedLoaded) return;
    this.pinnedLoaded = true;
    try {
      const raw = await getSetting(this.pinKey());
      if (raw) {
        const parsed = JSON.parse(raw) as { pinned?: string[]; unpinnedDefaults?: string[] };
        this.pinnedBranches = new Set(parsed.pinned ?? []);
        this.unpinnedDefaults = new Set(parsed.unpinnedDefaults ?? []);
      }
    } catch {
      // Best-effort — fall back to default (main/master) pinning this session.
    }
  }

  private async persistPinned(): Promise<void> {
    try {
      await setSetting(
        this.pinKey(),
        JSON.stringify({
          pinned: [...this.pinnedBranches],
          unpinnedDefaults: [...this.unpinnedDefaults],
        }),
      );
    } catch {
      // Best-effort — the in-memory selection still applies for this session.
    }
  }

  /** Switch the center panel between changes and history. Loads the graph
   *  lazily the first time history is shown. */
  async setView(mode: ViewMode): Promise<void> {
    this.view = mode;
    // Views not on screen during a refresh were marked out of date rather
    // than reloaded; catch up as they come back.
    if (mode === 'history' && (this.graph === null || this.stale.graph) && !this.graphLoading) {
      this.stale.graph = false;
      await this.loadGraph();
    } else if (mode === 'branches' && this.stale.branchStats) {
      this.stale.branchStats = false;
      await this.loadBranchStats();
    } else if (mode === 'stashes' && this.stale.stashInfo) {
      this.stale.stashInfo = false;
      await this.loadStashInfo();
    }
  }

  /** Data loaded for a view that went out of date while another view showed. */
  private stale = { graph: false, branchStats: false, stashInfo: false };

  /** History's commit-action requests (from the keymap / palette), handled
   *  by the History view, which owns the toasts and the branch picker. */
  historyAction = $state<{
    kind: 'revert' | 'copy-to-branch' | 'copy-sha' | 'file-history' | 'open-file';
    n: number;
  } | null>(null);
  /** New pull request asked for from the keymap (n), handled by the Pull
   *  Requests view. Bumped per request. */
  newPrRequest = $state(0);
  /** Branches' action requests (merge / push-or-publish / open PR), handled
   *  by the Branches view for its selected branch. */
  branchAction = $state<{
    /** `rebase`: onto the selected branch (else the base); `rebase-base`:
     *  onto the base branch, whatever is selected. */
    kind:
      | 'merge'
      | 'push'
      | 'open-pr'
      | 'copy-name'
      | 'clean-up'
      | 'rebase'
      | 'rebase-base'
      | 'compare';
    n: number;
  } | null>(null);
  /** Stage all / unstage all from the keymap (⌘⇧S / ⌘⇧U), handled by the
   *  Changes view so the keyboard follows the files to their new list. */
  changesAction = $state<{
    kind: 'stage-all' | 'unstage-all' | 'discard-all';
    n: number;
  } | null>(null);
  /** Stashes' "make a branch from it" request (⌘⌥N), for the selected stash. */
  stashBranchRequest = $state(0);
  /** A force push asked for, waiting for the page to confirm it. */
  forcePushPending = $state<{ branch: string; remote: string } | null>(null);

  /** History's filter chips (SPEC §4): this branch + main (default), every
   *  branch, or only my commits (across every branch). */
  historyFilter = $state<'branch' | 'all' | 'mine'>('branch');

  /** History narrowed to the commits that changed one file. */
  fileHistory = $state<{ path: string; oids: Set<string> } | null>(null);

  async showFileHistory(file: string): Promise<void> {
    try {
      const oids = await git.fileHistory(this.path, file);
      this.fileHistory = { path: file, oids: new Set(oids) };
      // Commits on other branches can't have touched HEAD's file history, but
      // the whole history makes sure older ones are loaded.
      if (this.historyFilter !== 'all') await this.setHistoryFilter('all');
    } catch (e) {
      this.fail(e, () => this.showFileHistory(file));
    }
  }

  /** The file shown with Blame (who last changed each line), and the commit
   *  it's shown as of (null: the latest). */
  blaming = $state<{ path: string; rev: string | null } | null>(null);

  showBlame(path: string, rev: string | null = null): void {
    this.blaming = { path, rev };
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
  #graphSig: string | null = null;
  /** Set by an action of ours (which may add a tag, say), so the next
   *  refresh reloads the graph whatever the tips. */
  #graphDirty = false;

  private graphSignature(): string | null {
    // A detached HEAD can move without any branch moving.
    if (this.status?.detached) return null;
    return JSON.stringify([
      this.graphLimit,
      this.historyFilter,
      this.branches.map((b) => [b.name, b.targetOid, b.isHead]),
      this.stashes.map((s) => s.oid),
    ]);
  }

  async loadGraph(): Promise<void> {
    // Only the latest request lands (a filter change can overtake a refresh).
    const n = ++this.graphRequest;
    this.graphLoading = true;
    const sig = this.graphSignature();
    try {
      const graph = await git.getCommitGraph(
        this.path,
        this.graphLimit,
        this.historyFilter === 'branch' ? 'branch' : 'all',
      );
      if (n === this.graphRequest) {
        this.graph = graph;
        this.#graphSig = sig;
        this.graphError = null;
      }
    } catch (e) {
      if (n === this.graphRequest) {
        this.graphError = describeError(e).message;
        this.fail(e, () => this.loadGraph());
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
        git.getCommit(this.path, oid),
        git.getCommitFiles(this.path, oid),
        adv.getSignatureStatus(this.path, oid).catch(() => null),
      ]);
      // Arrowing on through History can overtake a slow commit.
      if (this.selectedCommit !== oid) return;
      this.commitFileDiffs = {};
      this.commitDetail = { info, files, signature };
    } catch (e) {
      if (this.selectedCommit !== oid) return;
      this.fail(e, () => this.selectCommit(oid));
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
      await this.setView('history');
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
      diff = await git.getCommitFileDiff(this.path, oid, file);
    } catch {
      diff = 'error';
    }
    if (this.selectedCommit === oid)
      this.commitFileDiffs = { ...this.commitFileDiffs, [file]: diff };
  }

  /** True once a refresh has been attempted (success or failure), so the view's
   *  auto-load effect fires once rather than retrying a persistent failure in a
   *  loop. */
  loadedOnce = $state(false);

  private refreshGeneration = 0;

  /**
   * Reload the repository's state. `files` is the cheap kind, for a change to
   * working-tree files or the index only: status, the operation state and the
   * open diff. `all` reloads everything — in parallel — except data for views
   * that aren't showing, which is marked out of date and reloaded when its
   * view opens.
   */
  async refresh(scope: RefreshScope = 'all'): Promise<void> {
    const gen = ++this.refreshGeneration;
    const current = () => gen === this.refreshGeneration;
    this.loading = true;
    // Deliberately *not* clearing `error` here: refreshes also run on their own
    // (the file watcher fires right after a failed operation touches the
    // index), which used to wipe the message within half a second. An error
    // stays until it's dismissed or the next user action (`mutate`) starts.
    try {
      if (scope === 'files') {
        const [status, operation] = await Promise.all([
          git.getStatus(this.path),
          adv.operationState(this.path).catch(() => null),
        ]);
        if (!current()) return;
        this.status = status;
        if (operation) this.applyOperation(operation);
        if (this.selection) await this.reloadDiff();
        return;
      }
      const [, branches, remotes, stashes] = await Promise.all([
        // The status as soon as it's read, not once the branches (slow in a
        // big repository) are too: the file lists and the menu bar's ↑↓
        // follow it, and a newly opened repository has none until then.
        git.getStatus(this.path).then((status) => {
          if (current()) this.status = status;
        }),
        git.listBranches(this.path),
        git.listRemotes(this.path),
        adv.stashList(this.path),
      ]);
      if (!current()) return;
      this.branches = branches;
      this.remotes = remotes;
      this.stashes = stashes;
      this.lastFullRefresh = Date.now();
      await Promise.all([
        this.loadUnpushed(),
        this.loadIdentity(),
        this.loadRemoteOverview(),
        this.loadPinnedBranches(),
        // If the selected file no longer has changes, reload/clear its diff.
        this.selection ? this.reloadDiff() : null,
        this.loadAdvanced(),
        this.refreshViewData(),
      ]);
    } catch (e) {
      if (current()) this.fail(e, () => this.refresh(scope));
    } finally {
      if (current()) {
        this.loading = false;
        if (!this.loadedOnce) void this.loadWatchFailure();
        this.loadedOnce = true;
        this.runPendingRefresh();
      }
    }
  }

  /** Reload the History graph, branch stats and stash details if their view
   *  is showing; otherwise mark them out of date (see `setView`). */
  private refreshViewData(): Promise<unknown> {
    const jobs: Promise<void>[] = [];
    if (this.graph !== null) {
      // Nothing moved (a file saved, a fetch that brought nothing): keep the
      // graph rather than rebuild thousands of rows.
      const dirty = this.#graphDirty;
      this.#graphDirty = false;
      const sig = this.graphSignature();
      if (!dirty && sig !== null && sig === this.#graphSig) {
        // Up to date.
      } else if (this.view === 'history') jobs.push(this.loadGraph());
      else this.stale.graph = true;
    }
    if (this.branchStats !== null) {
      if (this.view === 'branches') jobs.push(this.loadBranchStats());
      else this.stale.branchStats = true;
    }
    if (this.stashInfo !== null) {
      if (this.view === 'stashes') jobs.push(this.loadStashInfo());
      else this.stale.stashInfo = true;
    }
    return Promise.all(jobs);
  }

  // ── Background refreshes (the file watcher) ────────────────────────────────
  // One at a time: a change during a refresh or an action is remembered and
  // refreshed once it ends (never dropped). A change to refs always refreshes
  // everything, even right after an action of the app's own: telling the
  // echo of its own writes from a commit or fetch made elsewhere in the same
  // moment isn't possible, and a stale branch list costs more than a second
  // refresh.

  /** Why this repo's files aren't watched (the app then checks them every
   *  few seconds itself), or null when they are. */
  watchFailure = $state<string | null>(null);

  async loadWatchFailure(): Promise<void> {
    try {
      this.watchFailure = await watchFailure(this.path);
    } catch {
      this.watchFailure = null;
    }
  }

  private pendingRefresh: RefreshScope | null = null;

  /** When everything was last reloaded (ms). */
  private lastFullRefresh = 0;

  /**
   * The window came back into use: re-read the files (a safety net for any
   * change the watcher missed), and everything else too if it's been a while.
   */
  refreshOnReturn(now = Date.now()): void {
    if (!this.loadedOnce) return;
    this.requestRefresh(now - this.lastFullRefresh > 60_000 ? 'all' : 'files');
  }

  /** A background change: refresh now, or once the current work ends. */
  requestRefresh(scope: RefreshScope): void {
    if (this.loading || this.busy) {
      this.pendingRefresh = this.pendingRefresh === 'all' ? 'all' : scope;
      return;
    }
    void this.refresh(scope);
  }

  private runPendingRefresh(): void {
    if (this.busy || !this.pendingRefresh) return;
    const scope = this.pendingRefresh;
    this.pendingRefresh = null;
    void this.refresh(scope);
  }

  /** Commits on this branch not on its remote yet (the Changes view's
   *  Committed card). */
  unpushed = $state.raw<import('$lib/types').UnpushedCommit[]>([]);

  /** Where the branch stands on its remote (the "On GitHub" card). */
  remoteOverview = $state<import('$lib/types').RemoteOverview | null>(null);

  #tickets = new Map<string, number>();
  /** A load of `key` starts: the returned check says whether it's still the
   *  latest one, so an older load that finishes last doesn't overwrite a
   *  newer one's result. */
  private ticket(key: string): () => boolean {
    const n = (this.#tickets.get(key) ?? 0) + 1;
    this.#tickets.set(key, n);
    return () => this.#tickets.get(key) === n;
  }

  /** Load the remote overview (best-effort: a failure shows none). */
  async loadRemoteOverview(): Promise<void> {
    const latest = this.ticket('remoteOverview');
    try {
      const overview = await git.remoteOverview(this.path);
      if (latest()) this.remoteOverview = overview;
    } catch {
      if (latest()) this.remoteOverview = null;
    }
  }

  /** Load the git-config identity (best-effort: a failure shows none). */
  async loadIdentity(): Promise<void> {
    const latest = this.ticket('identity');
    try {
      const identity = await git.gitIdentity(this.path);
      if (!latest()) return;
      this.identity = identity;
      this.identityChecked = true;
    } catch {
      if (latest()) this.identity = null;
    }
  }

  /** Save the name and email commits are made with (git config). */
  async setIdentity(name: string, email: string, global: boolean): Promise<void> {
    await this.mutate(async () => {
      this.identity = await git.setGitIdentity(this.path, name, email, global);
      this.identityChecked = true;
    });
  }

  /** Load the unpushed commits (best-effort: a failure shows none). */
  async loadUnpushed(): Promise<void> {
    const latest = this.ticket('unpushed');
    try {
      const unpushed = await git.unpushedCommits(this.path, 100);
      if (latest()) this.unpushed = unpushed;
    } catch {
      if (latest()) this.unpushed = [];
    }
  }

  /** Load per-branch stats (best-effort: a failure leaves the old ones).
   *  What's quick comes first; whether branches were squash- or rebase-merged
   *  (slow on a big repository) is then worked out in the background and the
   *  stats loaded again. Calls while one is running share it, plus one more
   *  afterwards so nothing that changed meanwhile is missed. */
  async loadBranchStats(): Promise<void> {
    if (this.#branchStatsRun) {
      this.#branchStatsAgain = true;
      return this.#branchStatsRun;
    }
    this.#branchStatsRun = (async () => {
      do {
        this.#branchStatsAgain = false;
        await this.#loadBranchStatsOnce();
      } while (this.#branchStatsAgain);
    })().finally(() => (this.#branchStatsRun = null));
    return this.#branchStatsRun;
  }

  #branchStatsRun: Promise<void> | null = null;
  #branchStatsAgain = false;

  async #loadBranchStatsOnce(): Promise<void> {
    try {
      this.branchStats = await git.branchStatsQuick(this.path);
      if (!this.branchStats.some((b) => b.mergeChecking)) return;
      await git.checkBranchMerges(this.path);
      this.branchStats = await git.branchStatsQuick(this.path);
    } catch {
      this.branchStats ??= [];
    }
  }

  /** Load worktrees, submodules, LFS, signing and bisect state (best-effort —
   *  a failure in any one does not fail the whole refresh). */
  async loadAdvanced(): Promise<void> {
    const latest = this.ticket('advanced');
    const results = await Promise.allSettled([
      adv.listWorktrees(this.path),
      adv.listSubmodules(this.path),
      adv.lfsStatus(this.path),
      adv.getSigningConfig(this.path),
      adv.bisectState(this.path),
      adv.operationState(this.path),
      forge.hasForge(this.path),
    ]);
    if (!latest()) return;
    if (results[0].status === 'fulfilled') this.worktrees = results[0].value;
    if (results[1].status === 'fulfilled') this.submodules = results[1].value;
    if (results[2].status === 'fulfilled') this.lfsPatterns = results[2].value?.patterns ?? [];
    if (results[3].status === 'fulfilled') this.signing = results[3].value;
    if (results[4].status === 'fulfilled') this.bisect = results[4].value;
    if (results[6].status === 'fulfilled') this.hasForge = results[6].value;
    if (results[5].status === 'fulfilled') this.applyOperation(results[5].value);
  }

  private applyOperation(op: OperationState): void {
    this.operation = op;
    // If the active conflict file was resolved, drop it.
    if (this.activeConflict && !op.conflicted.includes(this.activeConflict.path)) {
      this.activeConflict = null;
    }
  }

  // ── Conflict resolution ────────────────────────────────────────────────────

  /** Load a conflicted file into the merge editor. */
  async openConflict(file: string): Promise<void> {
    try {
      this.activeConflict = await adv.getConflict(this.path, file);
    } catch (e) {
      this.fail(e);
      this.activeConflict = null;
    }
  }

  /** Write a resolved file and mark it resolved, then refresh. */
  resolveConflict(file: string, resolved: string): Promise<void> {
    return this.mutate(async () => {
      await adv.resolveConflict(this.path, file, resolved);
      if (this.activeConflict?.path === file) this.activeConflict = null;
    });
  }

  /** Mark a file resolved using its current working-tree content (external edit). */
  markResolved(file: string): Promise<void> {
    return this.mutate(() => adv.markResolved(this.path, file));
  }

  /** Resolve a file by keeping one side's whole version, then refresh. */
  takeConflictSide(file: string, side: 'ours' | 'theirs'): Promise<void> {
    return this.mutate(async () => {
      await adv.takeConflictSide(this.path, file, side);
      if (this.activeConflict?.path === file) this.activeConflict = null;
    });
  }

  /** Open a working-tree file in its app (Settings › Open files with, else
   *  the OS default). A failure (say, the file is gone) shows as the error. */
  async openInExternalEditor(file: string): Promise<void> {
    try {
      await useOpenWith().open(this.path, file);
    } catch (e) {
      this.fail(e);
    }
  }

  /** Finish the in-progress operation (create the merge/pick/revert commit). */
  continueOperation(): Promise<void> {
    return this.mutate(async () => {
      await adv.continueOperation(this.path);
      this.activeConflict = null;
      this.clearSelection();
    });
  }

  /** Abort the in-progress operation, restoring the pre-op state. */
  abortOperation(): Promise<void> {
    return this.mutate(async () => {
      await adv.abortOperation(this.path);
      this.activeConflict = null;
      this.clearSelection();
    });
  }

  /** Select a file and load its diff (staged or unstaged side). */
  async select(file: string, staged: boolean): Promise<void> {
    this.selection = { file, staged };
    this.changesCommit = null;
    await this.reloadDiff();
  }

  clearSelection(): void {
    this.selection = null;
    this.changesCommit = null;
    this.diff = null;
  }

  private diffRequest = 0;
  private async reloadDiff(): Promise<void> {
    const n = ++this.diffRequest;
    if (!this.selection) {
      this.diff = null;
      return;
    }
    try {
      // The changes view shows the combined HEAD→worktree diff with per-line
      // staged flags (GitHub Desktop-style); staging is driven by the checkboxes.
      const diff = await git.getFileDiffFull(this.path, this.selection.file);
      if (n === this.diffRequest) this.diff = diff;
    } catch {
      // The file may no longer differ (e.g. after committing or discarding).
      if (n === this.diffRequest) this.diff = null;
    }
  }

  /** Set the exact set of staged lines for a file (index := HEAD + checked). */
  setStagedLines(file: string, selections: git.LineSelection[]): Promise<void> {
    return this.mutate(() => git.setStagedLines(this.path, file, selections));
  }

  /** Discard the given combined-diff lines, reverting them to HEAD. */
  discardSelectedLines(file: string, selections: git.LineSelection[]): Promise<void> {
    return this.mutate(() => git.discardSelectedLines(this.path, file, selections));
  }

  private async mutate(
    fn: () => Promise<void>,
    handled: (e: unknown) => boolean = () => false,
    retry: (() => unknown) | null = null,
  ): Promise<void> {
    this.busy = true;
    this.error = null;
    try {
      await fn();
      this.#graphDirty = true;
      // This refresh covers any background change seen meanwhile.
      this.pendingRefresh = null;
      await this.refresh();
    } catch (e) {
      // The caller shows this one itself.
      if (!handled(e)) this.fail(e, retry);
      throw e;
    } finally {
      this.busy = false;
      this.runPendingRefresh();
    }
  }

  /** Ignore files matching `pattern` (a .gitignore line). Resolves with
   *  whether the line was added (false: it was already there). */
  async addToGitignore(pattern: string): Promise<boolean> {
    let added = false;
    await this.mutate(async () => {
      added = await git.addToGitignore(this.path, pattern);
    });
    return added;
  }

  stage(file: string): Promise<void> {
    return this.mutate(() => git.stageFile(this.path, file));
  }

  unstage(file: string): Promise<void> {
    return this.mutate(() => git.unstageFile(this.path, file));
  }

  /** Stage every given file, refreshing once after the batch. */
  stageAll(files: string[]): Promise<void> {
    this.resetSections();
    return this.mutate(() => git.stageFiles(this.path, files));
  }

  /** Unstage every given file, refreshing once after the batch. */
  unstageAll(files: string[]): Promise<void> {
    this.resetSections();
    return this.mutate(() => git.unstageFiles(this.path, files));
  }

  /**
   * Stage everything with pending changes; if nothing is unstaged, unstage
   * all instead. Mirrors the Changes view's master checkbox so the keyboard
   * command and the checkbox behave identically.
   */
  toggleStageAll(): Promise<void> {
    const unstaged = this.status?.unstaged ?? [];
    if (unstaged.length > 0) return this.stageAll(unstaged.map((e) => e.path));
    const staged = this.status?.staged ?? [];
    if (staged.length === 0) return Promise.resolve();
    return this.unstageAll(staged.map((e) => e.path));
  }

  discard(file: string): Promise<void> {
    return this.mutate(() => git.discardChanges(this.path, file));
  }

  /** Discard several files at once; `stagedToo` throws away their staged
   *  changes as well (everything uncommitted in them). */
  discardFiles(files: string[], stagedToo: boolean): Promise<void> {
    return this.mutate(() => git.discardFiles(this.path, files, stagedToo));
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

  /**
   * Commit, running the secret scan first. If likely secrets are found they are
   * surfaced in `secretFindings` and the commit is held — the caller shows them
   * and re-invokes with `force: true` to proceed (non-blocking, plan §16).
   * Returns true if the commit was created, false if held on findings.
   *
   * `author` overrides the git-config identity so the user can commit as a
   * chosen linked account; `null` uses the repo's configured `user.name`/email.
   */
  async commit(
    message: string,
    force = false,
    author: git.CommitAuthor | null = null,
    verify = true,
  ): Promise<boolean> {
    if (!force) {
      try {
        const findings = await secrets.scanStagedSecrets(this.path);
        if (findings.length > 0) {
          this.secretFindings = findings;
          return false;
        }
      } catch (e) {
        // A scan failure must not block committing — log to error and proceed.
        this.fail(e);
      }
    }
    this.secretFindings = [];
    this.hookFailure = null;
    this.resetSections();
    try {
      // A hook's refusal is shown in the commit box, with its output.
      await this.mutate(
        async () => {
          await git.createCommit(this.path, message, author, verify);
        },
        (e) => (e as AppError | null)?.code === 'HOOK_FAILED',
      );
    } catch (e) {
      const err = e as AppError | null;
      if (err?.code !== 'HOOK_FAILED') throw e;
      this.hookFailure = {
        hook: err.message.match(/The (\S+) hook/)?.[1] ?? 'commit',
        message: err.message,
        output: err.detail ?? '',
      };
      return false;
    }
    return true;
  }

  /** Dismiss pending secret findings without committing. */
  dismissSecretFindings(): void {
    this.secretFindings = [];
  }

  // Secret-rule configuration.
  secretRules = $state<import('$lib/types').RuleInfo[]>([]);
  disabledSecretRules = $state<Set<string>>(new Set());

  async loadSecretRules(): Promise<void> {
    try {
      const [rules, disabled] = await Promise.all([
        secrets.listSecretRules(),
        secrets.getDisabledSecretRules(this.path),
      ]);
      this.secretRules = rules;
      this.disabledSecretRules = new Set(disabled);
    } catch (e) {
      this.fail(e);
    }
  }

  async toggleSecretRule(id: string, enabled: boolean): Promise<void> {
    const next = new Set(this.disabledSecretRules);
    if (enabled) next.delete(id);
    else next.add(id);
    this.disabledSecretRules = next;
    await secrets.setDisabledSecretRules(this.path, [...next]);
  }

  /** The repository's main branch: the base the app compares with (usually
   *  `main`) when it's a local branch, else a local main or master. */
  get mainBranch(): string | null {
    const local = new Set(this.branches.filter((b) => !b.isRemote).map((b) => b.shorthand));
    const base = this.remoteOverview?.base;
    if (base && local.has(base)) return base;
    return local.has('main') ? 'main' : local.has('master') ? 'master' : null;
  }

  /** Check out the main branch (⌘0). Returns what happened, for a toast. */
  async switchToMain(): Promise<'switched' | 'already' | 'none'> {
    const main = this.mainBranch;
    if (!main) return 'none';
    if (this.status?.branch === main) return 'already';
    await this.checkout(main);
    return 'switched';
  }

  async checkout(name: string): Promise<void> {
    this.resetSections();
    await this.mutate(async () => {
      await git.checkoutBranch(this.path, name);
      this.clearSelection();
    });
    this.detachedFrom = null;
  }

  /** A new branch at `startPoint` (a commit), or where you are. */
  async createBranch(name: string, checkout = true, startPoint?: string): Promise<void> {
    if (checkout) this.resetSections();
    await this.mutate(async () => {
      await git.createBranch(this.path, name, startPoint);
      if (checkout) await git.checkoutBranch(this.path, name);
    });
  }

  deleteBranch(name: string): Promise<void> {
    return this.mutate(() => git.deleteBranch(this.path, name));
  }

  /**
   * Done with the current branch: its work is already in the base (merged,
   * squashed or rebased) and its remote branch is gone. Brings the base up
   * to date from its remote branch when that's a fast-forward (the merge
   * usually lands there first), switches to it — uncommitted changes come
   * along — and deletes the branch. Resolves with what was done.
   */
  async leaveMergedBranch(): Promise<{ branch: string; base: string; pulled: number }> {
    const branch = this.status?.branch;
    const base = this.status?.baseBranch;
    if (!branch || !base || !this.status?.mergedInto) {
      throw new Error("This branch isn't known to be merged.");
    }
    let pulled = 0;
    this.resetSections();
    await this.mutate(async () => {
      try {
        const out = await git.pullBranch(this.path, base);
        if (out.kind === 'fastForwarded') pulled = out.commits;
      } catch {
        // Offline or refused: switch anyway; the base can be pulled later.
      }
      await git.checkoutBranch(this.path, base);
      this.clearSelection();
      await git.deleteBranch(this.path, branch);
    });
    this.detachedFrom = null;
    return { branch, base, pulled };
  }

  /**
   * Delete several branches in one go, refreshing once. Each target is a
   * local branch (`local`), its copy on a remote (`remote`, as
   * `<remote>/<branch>`), or both. Carries on past a failure; resolves with
   * the ones that failed and why.
   */
  async deleteBranches(
    targets: { local?: string; remote?: string }[],
  ): Promise<{ name: string; error: string }[]> {
    const failed: { name: string; error: string }[] = [];
    this.deletedTips = {};
    await this.mutate(async () => {
      for (const t of targets) {
        // The remote copy first: if that's refused, the local branch (and its
        // commits) are still here to try again.
        if (t.remote) {
          const slash = t.remote.indexOf('/');
          try {
            await git.deleteRemoteBranch(
              this.path,
              t.remote.slice(0, slash),
              t.remote.slice(slash + 1),
            );
          } catch (e) {
            failed.push({ name: t.remote, error: errorMessage(e) });
            continue;
          }
        }
        if (t.local) {
          try {
            // Noted first, for Undo.
            const tip = await this.#oidOf(`refs/heads/${t.local}`);
            await git.deleteBranch(this.path, t.local);
            if (tip) this.deletedTips[t.local] = tip;
          } catch (e) {
            failed.push({ name: t.local, error: errorMessage(e) });
          }
        }
      }
    });
    return failed;
  }

  /** The local branches the last deleteBranches deleted, and where each
   *  pointed: what its Undo makes again. */
  deletedTips: Record<string, string> = {};

  /** Make deleted branches again where they pointed (Undo). */
  restoreBranches(tips: Record<string, string>): Promise<void> {
    return this.mutate(async () => {
      for (const [name, oid] of Object.entries(tips)) await git.createBranch(this.path, name, oid);
    });
  }

  // ── Undo for merge, rebase and Undo commit ─────────────────────────────────

  /** Where HEAD is now, to go back to (Undo after a merge or rebase), when
   *  there are no uncommitted changes that going back could lose; else null. */
  async undoPoint(): Promise<string | null> {
    const s = this.status;
    if (!s || s.detached || s.staged.length || s.unstaged.length) return null;
    return this.#oidOf('HEAD');
  }

  /** The commit a revision names, or null. */
  async #oidOf(rev: string): Promise<string | null> {
    try {
      return (await git.getCommit(this.path, rev))?.oid ?? null;
    } catch {
      return null;
    }
  }

  /** The reflog shown (HEAD or a branch's name), or null when shut. */
  reflogOpen = $state<string | null>(null);

  /** Put `name` (HEAD or a local branch) back at `oid` (reflog Restore, Undo
   *  last operation). */
  restoreRef(name: string, oid: string, keepChanges: boolean): Promise<void> {
    return this.mutate(() => git.restoreRef(this.path, name, oid, keepChanges));
  }

  /** Put the branch back at `oid` (Undo after a merge or rebase). Refused
   *  when it would overwrite uncommitted or untracked files. */
  undoTo(oid: string): Promise<void> {
    return this.restoreRef('HEAD', oid, false);
  }

  /** Make the commit Undo commit took back again: its changes are still
   *  staged, so the branch just moves back onto it. */
  async redoCommit(oid: string, message: string): Promise<void> {
    await this.resetTo(oid, 'soft');
    if (getCommitDraft(this.path).trim() === message.trim()) {
      setCommitDraft(this.path, '');
      this.draftVersion += 1;
    }
  }

  renameBranch(oldName: string, newName: string): Promise<void> {
    return this.mutate(() => git.renameBranch(this.path, oldName, newName));
  }

  // ── Branch comparison (the Compare view) ─────────────────────────────────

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
      const result = await git.compareBranches(this.path, base, compare, sinceSplit);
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
    const st = this.status;
    const branch = st?.detached ? null : st?.branch;
    if (!branch) return null;
    const ov = this.remoteOverview;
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
      diff = await git.compareFileDiff(this.path, c.base, c.compare, c.sinceSplit, file);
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

  addRemote(name: string, url: string): Promise<void> {
    return this.mutate(() => git.addRemote(this.path, name, url));
  }

  // ── Tags (Branches › Tags; History › New tag…) ─────────────────────────────

  tags = $state.raw<git.TagInfo[] | null>(null);

  async loadTags(): Promise<void> {
    const latest = this.ticket('tags');
    try {
      const tags = await git.listTags(this.path);
      if (latest()) this.tags = tags;
    } catch {
      if (latest()) this.tags = [];
    }
  }

  async createTag(name: string, oid: string, message: string | null): Promise<void> {
    await this.mutate(() => git.createTag(this.path, name, oid, message));
    await this.loadTags();
  }

  async deleteTag(name: string): Promise<void> {
    await this.mutate(() => git.deleteTag(this.path, name));
    await this.loadTags();
  }

  /** Look at the code as tagged (a detached HEAD at its commit). */
  async checkoutTag(name: string): Promise<void> {
    const from = this.status?.branch ?? this.detachedFrom;
    this.resetSections();
    await this.mutate(() => git.checkoutTag(this.path, name));
    this.detachedFrom = from;
  }

  /** Push a tag to the sync remote, or delete it there. */
  pushTag(name: string, del = false): Promise<void> {
    return this.mutate(() => git.pushTag(this.path, this.syncRemote, name, del));
  }

  /** Rename remote `name` and/or point it at `url` (Repository settings). */
  async editRemote(name: string, newName: string, url: string): Promise<void> {
    const before = this.remotes.find((r) => r.name === name);
    await this.mutate(async () => {
      if (before && url.trim() !== before.url) await git.setRemoteUrl(this.path, name, url);
      if (newName.trim() && newName.trim() !== name)
        await git.renameRemote(this.path, name, newName.trim());
    });
  }

  removeRemote(name: string): Promise<void> {
    return this.mutate(() => git.removeRemote(this.path, name));
  }

  /** Make `branch` track a remote branch, or stop tracking (null). */
  setUpstream(branch: string, upstream: string | null): Promise<void> {
    return this.mutate(() => git.setUpstream(this.path, branch, upstream));
  }

  /** The remote to sync with: the current branch's upstream remote, else
   *  `origin`, else the first remote. Shared by the sync button and keys. */
  get syncRemote(): string {
    const upstream = this.status?.upstream;
    if (upstream && upstream.includes('/')) return upstream.split('/')[0];
    if (this.remotes.some((r) => r.name === 'origin')) return 'origin';
    return this.remotes[0]?.name ?? 'origin';
  }

  /** A background fetch (Settings › Fetch automatically): quiet — no busy
   *  state, no error notice — and skipped while anything else is running or
   *  there's no remote. Then the remote's state is read again. */
  async autoFetch(): Promise<boolean> {
    if (this.busy || this.loading || this.remotes.length === 0 || this.autoFetching) return false;
    this.autoFetching = true;
    this.autoFetchTriedAt = Date.now();
    try {
      await git.fetch(this.path, this.syncRemote);
    } catch {
      return false; // Offline, or asked for a password: try again next time.
    } finally {
      this.autoFetching = false;
    }
    this.requestRefresh('all');
    return true;
  }
  private autoFetching = false;
  /** When a background fetch was last tried (a failed one doesn't move
   *  `lastFetched`, and shouldn't be retried every minute). */
  autoFetchTriedAt = 0;

  // ── Sync progress and Cancel ──────────────────────────────────────────────

  /** The fetch, pull or push running now and how far it's got (the sync
   *  button shows it, with Cancel); null when none is. */
  transfer = $state<{
    op: git.TransferProgress['op'];
    phase: git.TransferProgress['phase'] | null;
    done: number;
    total: number;
    bytes: number;
    cancelling: boolean;
  } | null>(null);

  /** Run a fetch, pull or push, following its progress. */
  async #transfer<T>(op: git.TransferProgress['op'], fn: () => Promise<T>): Promise<T> {
    this.transfer = { op, phase: null, done: 0, total: 0, bytes: 0, cancelling: false };
    let stop: (() => void) | null = null;
    try {
      stop = await listen<git.TransferProgress>(git.TRANSFER_EVENT, (e) => {
        const p = e.payload;
        if (p.path !== this.path || !this.transfer) return;
        this.transfer = {
          ...this.transfer,
          phase: p.phase,
          done: p.done,
          total: p.total,
          bytes: p.bytes,
        };
      });
    } catch {
      // No progress, but the transfer itself still runs.
    }
    try {
      return await fn();
    } finally {
      stop?.();
      this.transfer = null;
    }
  }

  /** Stop the running fetch, pull or push. A push can only be stopped before
   *  it starts sending. */
  async cancelTransfer(): Promise<void> {
    if (!this.transfer || this.transfer.cancelling) return;
    this.transfer = { ...this.transfer, cancelling: true };
    await git.cancelTransfer(this.path).catch(() => {});
  }

  /** A cancelled transfer isn't a failure: nothing to report. */
  #stopped = (e: unknown): boolean => (e as { code?: string } | null)?.code === 'CANCELLED';

  fetch(remote = 'origin'): Promise<void> {
    this.resetSections();
    return this.mutate(
      () => this.#transfer('fetch', () => git.fetch(this.path, remote)),
      this.#stopped,
      () => this.fetch(remote),
    );
  }

  async pull(remote = 'origin'): Promise<git.PullOutcome> {
    let outcome: git.PullOutcome = 'upToDate';
    this.resetSections();
    await this.mutate(async () => {
      outcome = await this.#transfer('pull', () => git.pull(this.path, remote));
    }, this.#stopped);
    return outcome;
  }

  /** Update another branch from its remote branch without switching to it
   *  (Branches › Pull): only ever a fast-forward. */
  async pullBranch(name: string): Promise<git.BranchPullOutcome> {
    let outcome: git.BranchPullOutcome = { kind: 'upToDate' };
    await this.mutate(async () => {
      outcome = await git.pullBranch(this.path, name);
    });
    return outcome;
  }

  /** The current branch and its remote branch have each gone their own way,
   *  so a plain push would be refused. */
  get diverged(): boolean {
    const s = this.status;
    return (
      !!s?.branch &&
      !s.detached &&
      !!s.upstream &&
      !s.upstreamGone &&
      (s.ahead ?? 0) > 0 &&
      (s.behind ?? 0) > 0
    );
  }

  /** Diverged because a rebase or amend here rewrote commits already pushed:
   *  a force push replaces them. When a teammate pushed instead, it's a pull
   *  (force pushing would throw their work away), so this is false. */
  get needsForcePush(): boolean {
    return this.diverged && !!this.status?.upstreamRewritten;
  }

  /** Ask to force push the current branch; the page asks to confirm first. */
  requestForcePush(): void {
    const branch = this.status?.branch;
    if (!branch || this.status?.detached || !this.remotes.length) return;
    this.forcePushPending = { branch, remote: this.syncRemote };
  }

  /** Push the current branch; `force` overwrites a diverged remote branch. */
  push(remote = 'origin', force = false): Promise<void> {
    this.resetSections();
    return this.mutate(
      () => this.#transfer('push', () => git.push(this.path, remote, force)),
      this.#stopped,
      // A force push asks first; don't repeat it from a toast.
      force ? null : () => this.push(remote),
    );
  }

  // ── Stash ────────────────────────────────────────────────────────────────

  stashSave(message: string | null, includeUntracked = false): Promise<void> {
    return this.mutate(async () => {
      await adv.stashSave(this.path, message, includeUntracked);
    });
  }

  /** Stash some files, only what's staged, or everything but keep the index. */
  stashSaveWith(message: string | null, options: adv.StashOptions): Promise<void> {
    return this.mutate(async () => {
      await adv.stashSaveWith(this.path, message, options);
    });
  }

  /** The Stashes view's details for every stash (null until first shown;
   *  kept fresh on every refresh after that). */
  stashInfo = $state.raw<import('$lib/types').StashInfo[] | null>(null);

  async loadStashInfo(): Promise<void> {
    try {
      this.stashInfo = await adv.stashOverview(this.path);
    } catch {
      this.stashInfo ??= [];
    }
  }

  /** Stash current changes, switch to the stash's branch, restore it. */
  stashSwitchAndRestore(oid: string, branch: string): Promise<void> {
    this.resetSections();
    return this.mutate(() => adv.stashSwitchAndRestore(this.path, oid, branch));
  }

  /** Make a new branch from a stash, restoring it there. */
  stashToBranch(oid: string, name: string): Promise<void> {
    this.resetSections();
    return this.mutate(() => adv.stashToBranch(this.path, oid, name));
  }

  stashRename(oid: string, message: string): Promise<void> {
    return this.mutate(() => adv.stashRename(this.path, oid, message));
  }

  /** Stashes are named by oid: their positions shift. `null` is the newest. */
  stashApply(oid: string | null): Promise<void> {
    return this.mutate(() => adv.stashApply(this.path, oid));
  }

  stashPop(oid: string | null): Promise<void> {
    return this.mutate(() => adv.stashPop(this.path, oid));
  }

  stashDrop(oid: string): Promise<void> {
    return this.mutate(() => adv.stashDrop(this.path, oid));
  }

  /** Put a dropped stash back (Undo). */
  stashRestore(stash: import('$lib/types').StashInfo): Promise<void> {
    const message = stash.branch ? `On ${stash.branch}: ${stash.summary}` : stash.summary;
    return this.mutate(() => adv.stashRestore(this.path, stash.oid, message));
  }

  // ── Cherry-pick / rebase ──────────────────────────────────────────────────

  /** Cherry-pick a commit onto HEAD. Returns null when it hit conflicts. */
  async cherryPick(oid: string): Promise<string | null> {
    let result: string | null = null;
    await this.mutate(async () => {
      result = await adv.cherryPick(this.path, oid);
    });
    return result;
  }

  // ── Branches view actions (SPEC §5) ─────────────────────────────────────

  /** Push a local branch (checked out or not) and track it. */
  publishBranch(branch: string, remote = this.syncRemote): Promise<void> {
    return this.mutate(() => git.pushBranch(this.path, remote, branch));
  }

  /** Switch to a teammate's remote branch via a local tracking copy. */
  async switchToRemoteBranch(remoteBranch: string): Promise<string> {
    let local = '';
    this.resetSections();
    await this.mutate(async () => {
      local = await git.checkoutRemoteBranch(this.path, remoteBranch);
      this.clearSelection();
    });
    return local;
  }

  /** Merge a branch into the current one. */
  async mergeIntoCurrent(branch: string): Promise<git.PullOutcome> {
    let outcome: git.PullOutcome = 'upToDate';
    this.resetSections();
    await this.mutate(async () => {
      outcome = await git.mergeBranch(this.path, branch);
    });
    return outcome;
  }

  // ── History's commit actions (SPEC §4) ──────────────────────────────────

  /** The branch you were on before checking out a commit: where "Back to"
   *  goes. */
  detachedFrom = $state<string | null>(null);

  /** Look at the code as it was: a detached checkout of `oid`. */
  async checkoutCommit(oid: string): Promise<void> {
    const from = this.status?.branch ?? this.detachedFrom;
    this.resetSections();
    await this.mutate(() => adv.checkoutCommit(this.path, oid));
    this.detachedFrom = from;
  }

  /** The short id of the commit checked out when not on a branch. */
  get detachedAt(): string | null {
    if (!this.status?.detached) return null;
    return this.graph?.commits.find((c) => c.refs.some((r) => r.kind === 'head'))?.shortOid ?? null;
  }

  /** The commit Undo commit would take back: the branch's latest, while it
   *  hasn't been pushed. Null when there's none (or no branch). */
  get undoableCommit(): import('$lib/types').UnpushedCommit | null {
    if (!this.status || this.status.detached) return null;
    return this.unpushed[0] ?? null;
  }

  /** Replace the latest commit with one made of it plus what's staged, and
   *  `message` (the commit box's Amend). False when it was refused. */
  async amend(
    message: string,
    author: git.CommitAuthor | null = null,
    force = false,
  ): Promise<boolean> {
    if (!force && (this.status?.staged.length ?? 0) > 0) {
      try {
        const findings = await secrets.scanStagedSecrets(this.path);
        if (findings.length > 0) {
          this.secretFindings = findings;
          return false;
        }
      } catch (e) {
        this.fail(e);
      }
    }
    this.secretFindings = [];
    this.hookFailure = null;
    this.resetSections();
    try {
      await this.mutate(async () => {
        await git.amendCommit(this.path, message, author);
      });
      return true;
    } catch {
      return false;
    }
  }

  /** Move the branch to commit `oid` (History › Reset branch to here…). */
  resetTo(oid: string, mode: adv.ResetMode): Promise<void> {
    this.resetSections();
    return this.mutate(() => adv.resetToCommit(this.path, oid, mode));
  }

  /** Undo the branch's latest commit, if it hasn't been pushed, as if it
   *  hadn't been made: its changes come back staged, and its message back in
   *  the commit box (unless a message is being written there). False when
   *  there was nothing to undo or it was refused (the reason in `error`);
   *  else the commit and its message, for Undo's own Undo (redoCommit). */
  async undoLastCommit(): Promise<{ oid: string; message: string } | null> {
    const c = this.undoableCommit;
    if (!c) {
      this.fail({
        code: 'REFUSED',
        message: this.status?.detached
          ? "You're not on a branch, so there's no latest commit to undo."
          : 'Every commit on this branch has been pushed: use Revert commit in History instead.',
      });
      return null;
    }
    let message = '';
    this.resetSections();
    try {
      await this.mutate(async () => {
        message = await adv.undoLastCommit(this.path, c.oid);
      });
    } catch {
      return null;
    }
    if (message && !getCommitDraft(this.path).trim()) {
      setCommitDraft(this.path, message);
      this.draftVersion += 1;
    }
    return { oid: c.oid, message };
  }

  /** Revert `oid`: a new commit that reverses it. Null on conflicts. */
  async revertCommit(oid: string): Promise<string | null> {
    let result: string | null = null;
    this.resetSections();
    await this.mutate(async () => {
      result = await adv.revertCommit(this.path, oid);
    });
    return result;
  }

  /** Copy `oid` onto `branch`. Null when it stopped on conflicts (current
   *  branch) or the change was already there. */
  async copyToBranch(oid: string, branch: string): Promise<string | null> {
    let result: string | null = null;
    await this.mutate(async () => {
      result = await adv.cherryPickOnto(this.path, oid, branch);
    });
    return result;
  }

  /** Move unpushed commits to `branch` (made for them when `create`). Null
   *  if it was refused (the reason shows as the error). */
  async moveCommits(
    oids: string[],
    branch: string,
    create: boolean,
  ): Promise<adv.MovedCommits | null> {
    let result: adv.MovedCommits | null = null;
    this.resetSections();
    try {
      await this.mutate(async () => {
        result = await adv.moveCommits(this.path, oids, branch, create);
        if (this.changesCommit && oids.includes(this.changesCommit)) this.changesCommit = null;
      });
    } catch {
      return null;
    }
    return result;
  }

  /** Run an interactive rebase; reloads the graph afterwards. */
  async runRebase(base: string, todos: RebaseTodo[]): Promise<RebaseResult> {
    let result!: RebaseResult;
    await this.mutate(async () => {
      result = await adv.runRebase(this.path, base, todos);
      this.clearSelection();
      this.commitDetail = null;
      this.selectedCommit = null;
    });
    return result;
  }

  // ── Worktrees ─────────────────────────────────────────────────────────────

  /** Add a worktree (see `adv.addWorktree`); resolves with its details. */
  async addWorktree(
    worktreePath: string,
    branch: string,
    create: boolean,
    base: string | null = null,
  ): Promise<WorktreeInfo> {
    let info!: WorktreeInfo;
    await this.mutate(async () => {
      info = await adv.addWorktree(this.path, worktreePath, branch, create, base);
    });
    if (this.branchStats !== null) void this.loadBranchStats();
    return info;
  }

  removeWorktree(name: string, force = false): Promise<void> {
    return this.mutate(() => adv.removeWorktree(this.path, name, force));
  }

  setWorktreeLocked(name: string, locked: boolean, reason: string | null = null): Promise<void> {
    return this.mutate(() => adv.setWorktreeLocked(this.path, name, locked, reason));
  }

  // ── Submodules ────────────────────────────────────────────────────────────

  addSubmodule(url: string, subPath: string): Promise<void> {
    return this.mutate(async () => {
      await adv.addSubmodule(this.path, url, subPath);
    });
  }

  initSubmodule(name: string): Promise<void> {
    return this.mutate(() => adv.initSubmodule(this.path, name));
  }

  updateSubmodule(name: string): Promise<void> {
    return this.mutate(() => adv.updateSubmodule(this.path, name));
  }

  // ── LFS ────────────────────────────────────────────────────────────────────

  lfsTrack(pattern: string): Promise<void> {
    return this.mutate(() => adv.lfsTrack(this.path, pattern));
  }

  lfsUntrack(pattern: string): Promise<void> {
    return this.mutate(() => adv.lfsUntrack(this.path, pattern));
  }

  lfsPull(): Promise<void> {
    return this.mutate(() => adv.lfsPull(this.path));
  }

  // ── Signing ─────────────────────────────────────────────────────────────────

  async setSigning(
    signCommits: boolean,
    signingKey: string | null,
    format: string | null,
  ): Promise<void> {
    await this.mutate(async () => {
      await adv.setSigningConfig(this.path, signCommits, signingKey, format);
    });
  }

  // ── Bisect ────────────────────────────────────────────────────────────────

  async bisectStart(good: string, bad: string): Promise<void> {
    await this.mutate(async () => {
      this.bisect = await adv.bisectStart(this.path, good, bad);
    });
  }

  async bisectMark(status: 'good' | 'bad' | 'skip'): Promise<void> {
    await this.mutate(async () => {
      this.bisect = await adv.bisectMark(this.path, status);
    });
  }

  async bisectReset(): Promise<void> {
    await this.mutate(async () => {
      await adv.bisectReset(this.path);
      this.bisect = {
        inProgress: false,
        current: null,
        remaining: 0,
        firstBad: null,
        possiblyFirstBad: [],
      };
    });
  }

  // ── Forge (PR/MR/CI) ──────────────────────────────────────────────────────

  /** True once a PR fetch has been attempted (success or failure), so the UI's
   *  auto-load effect fires exactly once rather than looping on an empty/failed
   *  result. */
  prLoaded = $state(false);

  /** No account is linked for this repo's forge, so its pull requests can't
   *  be fetched (the Pull requests view offers to link one). */
  prNeedsAccount = $state(false);

  async loadPullRequests(): Promise<void> {
    if (!this.hasForge) return;
    const latest = this.ticket('pullRequests');
    this.prLoading = true;
    try {
      const prs = await forge.listPullRequests(this.path);
      if (!latest()) return;
      this.pullRequests = prs;
      this.prNeedsAccount = false;
      // Rows keep their last checks and size while fresh ones load; those
      // of pull requests no longer open are dropped.
      this.#keepRowInfoFor(new Set(prs.map((p) => p.number)));
      this.prSyncedAt = Math.floor(Date.now() / 1000);
      // Merged and closed ones are fetched again when next shown; a search
      // of them under way still lands (and isn't left loading for ever).
      this.#prOtherStale = { merged: true, closed: true };
    } catch (e) {
      if (!latest()) return;
      const code = (e as AppError | null)?.code;
      if (code === 'NO_ACCOUNT' || code === 'NO_TOKEN') {
        // Not an error: nothing's linked yet. (This also runs in the
        // background on every open, for the sidebar's count.)
        this.prNeedsAccount = true;
        this.pullRequests = [];
      } else if (this.view === 'prs') {
        // Elsewhere it's a background load for the count: stay quiet.
        this.fail(e, () => this.loadPullRequests());
      }
    } finally {
      if (latest()) {
        this.prLoading = false;
        this.prLoaded = true;
      }
    }
  }

  /** Refresh everything on the Pull requests screen: the list, every row's
   *  checks and size, and the selected one's checks, reviews, comments and
   *  files (which stay showing while they're fetched again). */
  async refreshPullRequests(): Promise<void> {
    this.prRowAt.clear();
    for (const c of this.prCache.values()) c.at = 0;
    await this.loadPullRequests();
    const sel = this.selectedPr;
    if (!sel) return;
    const fresh = this.pullRequests.find((p) => p.number === sel.number) ?? sel;
    await this.selectPr(fresh);
  }

  /** Merged or closed PRs: the first page (fetched once per sync and
   *  search), searched on the forge when `query` isn't empty. Null while a
   *  new search loads. */
  async loadPrState(state: 'merged' | 'closed', query = ''): Promise<void> {
    query = query.trim();
    const sameQuery = this.prOther[state] !== null && this.prOtherQuery[state] === query;
    if (sameQuery && !this.#prOtherStale[state]) return;
    const token = ++this.#prOtherToken[state];
    this.#prOtherStale = { ...this.#prOtherStale, [state]: false };
    this.prOtherQuery = { ...this.prOtherQuery, [state]: query };
    // A new search shows as loading; a resync keeps the list meanwhile.
    if (!sameQuery) {
      this.prOther = { ...this.prOther, [state]: null };
      this.prOtherNext = { ...this.prOtherNext, [state]: null };
    }
    try {
      const page = await forge.listPullRequestPage(this.path, state, query);
      if (token !== this.#prOtherToken[state]) return;
      this.prOther = { ...this.prOther, [state]: page.items };
      this.prOtherNext = { ...this.prOtherNext, [state]: page.next };
    } catch (e) {
      if (token !== this.#prOtherToken[state]) return;
      this.fail(e, () => this.loadPrState(state, query));
      this.prOther = { ...this.prOther, [state]: [] };
    }
  }

  /** The next page of merged or closed PRs, added to the list. */
  async loadMorePrs(state: 'merged' | 'closed'): Promise<void> {
    const cursor = this.prOtherNext[state];
    const have = this.prOther[state];
    if (!cursor || !have || this.prOtherMoreLoading[state]) return;
    const token = this.#prOtherToken[state];
    this.prOtherMoreLoading = { ...this.prOtherMoreLoading, [state]: true };
    try {
      const page = await forge.listPullRequestPage(
        this.path,
        state,
        this.prOtherQuery[state],
        cursor,
      );
      if (token !== this.#prOtherToken[state]) return;
      const seen = new Set(have.map((p) => p.number));
      this.prOther = {
        ...this.prOther,
        [state]: [...have, ...page.items.filter((p) => !seen.has(p.number))],
      };
      this.prOtherNext = { ...this.prOtherNext, [state]: page.next };
    } catch (e) {
      if (token === this.#prOtherToken[state]) this.fail(e, () => this.loadMorePrs(state));
    } finally {
      if (token === this.#prOtherToken[state])
        this.prOtherMoreLoading = { ...this.prOtherMoreLoading, [state]: false };
    }
  }

  /** Checks and size for each open PR row, a few at a time. */
  async loadPrRowInfo(prs: PullRequest[]): Promise<void> {
    const now = Date.now();
    const queue = prs.filter((p) => now - (this.prRowAt.get(p.number) ?? 0) > PR_FRESH_MS);
    for (const p of queue) this.prRowAt.set(p.number, now);
    const worker = async () => {
      for (let pr = queue.shift(); pr; pr = queue.shift()) {
        const [ci, details] = await Promise.all([
          (async () => forge.getCiStatus(this.path, pr.headSha ?? pr.sourceBranch))().catch(
            () => null,
          ),
          (async () => forge.getPrDetails(this.path, pr.number))().catch(() => null),
        ]);
        // In place: each row reads only its own entry.
        this.prRowInfo[pr.number] = { ci, details };
      }
    };
    await Promise.all([worker(), worker(), worker()]);
  }

  /** Fetch the checks again for open PRs whose checks are still running (the
   *  selected one's included), so their rows and details keep up. */
  async refreshRunningChecks(prs: PullRequest[]): Promise<void> {
    const runningIn = (c: CiStatus | null | undefined) =>
      !!c?.checks.some((x) => x.status === 'pending');
    const sel = this.selectedPr?.number;
    const due = prs.filter(
      (p) =>
        runningIn(this.prRowInfo[p.number]?.ci) || (p.number === sel && runningIn(this.prCiStatus)),
    );
    await Promise.all(
      due.map(async (pr) => {
        const ci = await forge
          .getCiStatus(this.path, pr.headSha ?? pr.sourceBranch)
          .catch(() => undefined);
        if (ci === undefined) return;
        const row = this.prRowInfo[pr.number];
        this.prRowInfo[pr.number] = { ci, details: row?.details ?? null };
        const cached = this.prCache.get(pr.number);
        if (cached) cached.ci = ci;
        if (this.selectedPr?.number === pr.number) this.prCiStatus = ci;
      }),
    );
  }

  /** Each PR's details as last loaded, so going back to one shows it at once
   *  (then refreshes it quietly). Not reactive: read only in selectPr. */
  private prCache = new Map<
    number,
    {
      comments: ReviewComment[];
      ci: CiStatus | null;
      diffs: FileDiff[];
      reviews: Review[];
      details: PrDetails | null;
      at: number;
    }
  >();

  /** When each row's checks and size were last asked for. */
  private prRowAt = new Map<number, number>();

  /** Remember `number`'s details as the most recently used, forgetting the
   *  least recently used beyond PR_CACHE_MAX (each holds a whole diff). */
  #cachePr(number: number, entry: NonNullable<ReturnType<typeof this.prCache.get>>): void {
    this.prCache.delete(number);
    this.prCache.set(number, entry);
    while (this.prCache.size > PR_CACHE_MAX) {
      const oldest = this.prCache.keys().next().value;
      if (oldest === undefined) break;
      this.prCache.delete(oldest);
    }
  }

  /** Drop row checks and sizes for pull requests not in `open`. */
  #keepRowInfoFor(open: Set<number>): void {
    for (const n of this.prRowAt.keys()) if (!open.has(n)) this.prRowAt.delete(n);
    if (Object.keys(this.prRowInfo).some((n) => !open.has(Number(n)))) {
      this.prRowInfo = Object.fromEntries(
        Object.entries(this.prRowInfo).filter(([n]) => open.has(Number(n))),
      );
    }
  }

  /** Select a PR and load its comments, CI status and file diff — from the
   *  cache straight away when it's been shown before, refreshed in the
   *  background once that copy is more than a few seconds old. */
  async selectPr(pr: PullRequest): Promise<void> {
    this.selectedPr = pr;
    const cached = this.prCache.get(pr.number);
    if (cached) {
      this.#cachePr(pr.number, cached); // Now the most recently used.
      this.prComments = cached.comments;
      this.prCiStatus = cached.ci;
      this.prReviews = cached.reviews;
      this.prDetails = cached.details;
      this.prDiffs = cached.diffs;
      this.prSelectedFile = cached.diffs[0]?.path ?? null;
      this.prDiffLoading = false;
      if (Date.now() - cached.at < PR_FRESH_MS) return;
    } else {
      this.prComments = [];
      this.prCiStatus = null;
      this.prReviews = [];
      this.prDetails = null;
      this.prDiffs = [];
      this.prSelectedFile = null;
      this.prDiffLoading = true;
    }
    try {
      const [comments, ci, diffs, reviews, details] = await Promise.all([
        forge.getPrComments(this.path, pr.number),
        forge.getCiStatus(this.path, pr.headSha ?? pr.sourceBranch).catch(() => null),
        forge.getPrDiff(this.path, pr.number).catch(() => []),
        (async () => forge.getPrReviews(this.path, pr.number))().catch(() => []),
        (async () => forge.getPrDetails(this.path, pr.number))().catch(() => null),
      ]);
      this.#cachePr(pr.number, { comments, ci, diffs, reviews, details, at: Date.now() });
      if (details) this.prRowInfo[pr.number] = { ci, details };
      if (this.selectedPr?.number !== pr.number) return;
      this.prComments = comments;
      this.prReviews = reviews;
      this.prDetails = details;
      this.prCiStatus = ci;
      // A background refresh keeps the file you're looking at.
      const keep = cached && diffs.some((d) => d.path === this.prSelectedFile);
      this.prDiffs = diffs;
      if (!keep) this.prSelectedFile = diffs[0]?.path ?? null;
    } catch (e) {
      // With a cached copy showing, a failed refresh isn't worth an error.
      if (!cached) this.fail(e, () => this.selectPr(pr));
    } finally {
      if (this.selectedPr?.number === pr.number) this.prDiffLoading = false;
    }
  }

  /** The currently-selected PR file's diff. */
  get prCurrentDiff(): FileDiff | null {
    return this.prDiffs.find((d) => d.path === this.prSelectedFile) ?? null;
  }

  closePr(): void {
    this.selectedPr = null;
    this.prComments = [];
    this.prReviews = [];
    this.prDetails = null;
    this.prCiStatus = null;
    this.prDiffs = [];
    this.prSelectedFile = null;
  }

  async postPrComment(body: string): Promise<void> {
    if (!this.selectedPr) return;
    const number = this.selectedPr.number;
    this.error = null;
    try {
      await forge.postPrComment(this.path, number, body);
      this.prComments = await forge.getPrComments(this.path, number);
      const cached = this.prCache.get(number);
      if (cached) cached.comments = this.prComments;
    } catch (e) {
      this.fail(e);
      throw e;
    }
  }

  /** Asked to merge the selected pull request (its shortcut, from the keymap). */
  mergePrRequest = $state(0);

  /**
   * Merge the selected pull request on the forge. With `deleteBranch`, then
   * delete its branch: on the remote (only when it's known to be this
   * repository's, never a fork's) and the local copy, unless that's checked
   * out or has commits the remote branch didn't. Resolves with what was kept
   * and why, for the toast.
   */
  async mergePr(
    method: import('$lib/types').MergeMethod,
    deleteBranch = false,
  ): Promise<{ deleted: string[]; kept: string[] }> {
    const out = { deleted: [] as string[], kept: [] as string[] };
    const pr = this.selectedPr;
    if (!pr) return out;
    await this.mutate(async () => {
      await forge.mergePr(this.path, pr.number, method);
      this.closePr();
      if (deleteBranch && this.canDeletePrBranch(pr)) {
        const src = pr.sourceBranch;
        const remote = this.syncRemote;
        const tracking = this.branches.find(
          (b) => b.isRemote && b.shorthand === `${remote}/${src}`,
        );
        try {
          await git.deleteRemoteBranch(this.path, remote, src);
          out.deleted.push(`${remote}/${src}`);
        } catch (e) {
          out.kept.push(`${remote}/${src} (${errorMessage(e)})`);
        }
        const local = this.branches.find((b) => !b.isRemote && b.shorthand === src);
        if (local) {
          if (local.isHead || this.status?.branch === src) {
            out.kept.push(`${src} (checked out)`);
          } else if (tracking && local.targetOid !== tracking.targetOid) {
            out.kept.push(`${src} (has commits that weren't in the pull request)`);
          } else {
            try {
              await git.deleteBranch(this.path, src);
              out.deleted.push(src);
            } catch (e) {
              out.kept.push(`${src} (${errorMessage(e)})`);
            }
          }
        }
      }
      await this.loadPullRequests();
    });
    return out;
  }

  /** Whether a pull request's branch can be deleted after merging: it's in
   *  this repository (the forge said so) and isn't the branch it merges into. */
  canDeletePrBranch(pr: PullRequest): boolean {
    return pr.fromFork === false && pr.sourceBranch !== pr.targetBranch && !!pr.sourceBranch;
  }

  private async refreshPrDetails(number: number): Promise<void> {
    try {
      const d = await forge.getPrDetails(this.path, number);
      const cached = this.prCache.get(number);
      if (cached) cached.details = d;
      if (this.selectedPr?.number === number) this.prDetails = d;
    } catch {
      // Keep what's shown.
    }
  }

  async resolvePrThread(threadId: string, resolved: boolean): Promise<void> {
    const pr = this.selectedPr;
    if (!pr) return;
    try {
      await forge.resolvePrThread(this.path, pr.number, threadId, resolved);
      await this.refreshPrDetails(pr.number);
    } catch (e) {
      this.fail(e);
      throw e;
    }
  }

  async replyPrThread(threadId: string, body: string): Promise<void> {
    const pr = this.selectedPr;
    if (!pr) return;
    try {
      await forge.replyPrThread(this.path, pr.number, threadId, body);
      await this.refreshPrDetails(pr.number);
    } catch (e) {
      this.fail(e);
      throw e;
    }
  }

  /** Run a forge action on the selected pull request, then reload it and the
   *  list; `patch` updates the entry shown meanwhile. */
  async #prAction(
    fn: (number: number) => Promise<void>,
    patch: Partial<PullRequest> = {},
    pr: PullRequest | null = this.selectedPr,
  ): Promise<void> {
    if (!pr) return;
    this.error = null;
    try {
      await fn(pr.number);
    } catch (e) {
      this.fail(e);
      throw e;
    }
    if (Object.keys(patch).length) {
      const next = { ...pr, ...patch };
      if (this.selectedPr?.number === pr.number) this.selectedPr = next;
      this.pullRequests = this.pullRequests.map((p) => (p.number === pr.number ? next : p));
    }
    if (this.selectedPr?.number === pr.number) {
      await this.refreshPrDetails(pr.number);
      try {
        this.prReviews = await forge.getPrReviews(this.path, pr.number);
      } catch {
        // Keep what's shown.
      }
    }
    void this.loadPullRequests().catch(() => {});
  }

  /** Approve the selected pull request, ask for changes, or comment, as a review. */
  submitPrReview(verdict: import('$lib/types').ReviewVerdict, body: string): Promise<void> {
    return this.#prAction((n) => forge.submitPrReview(this.path, n, verdict, body));
  }

  /** Close a pull request (the selected one) without merging, or reopen it. */
  setPrOpen(open: boolean, pr: PullRequest | null = this.selectedPr): Promise<void> {
    return this.#prAction(
      (n) => forge.setPrOpen(this.path, n, open),
      { state: open ? 'open' : 'closed' },
      pr,
    );
  }

  /** Take the selected pull request out of draft. */
  markPrReady(): Promise<void> {
    return this.#prAction((n) => forge.markPrReady(this.path, n), { draft: false });
  }

  /** Merge the selected pull request by itself once its checks pass, or stop that. */
  setPrAutoMerge(method: import('$lib/types').MergeMethod, on: boolean): Promise<void> {
    return this.#prAction((n) => forge.setPrAutoMerge(this.path, n, method, on));
  }

  async requestPrReview(reviewers: string[]): Promise<void> {
    const pr = this.selectedPr;
    if (!pr || !reviewers.length) return;
    try {
      await forge.requestPrReview(this.path, pr.number, reviewers);
      const add = reviewers.filter((r) => !pr.requestedReviewers.includes(r));
      const next = { ...pr, requestedReviewers: [...pr.requestedReviewers, ...add] };
      this.selectedPr = next;
      this.pullRequests = this.pullRequests.map((p) => (p.number === pr.number ? next : p));
    } catch (e) {
      this.fail(e);
      throw e;
    }
  }

  async rerunPrChecks(): Promise<void> {
    const pr = this.selectedPr;
    if (!pr) return;
    try {
      await forge.rerunPrChecks(this.path, pr.number, pr.sourceBranch);
      this.prCiStatus = await forge
        .getCiStatus(this.path, pr.headSha ?? pr.sourceBranch)
        .catch(() => this.prCiStatus);
      const cached = this.prCache.get(pr.number);
      if (cached) cached.ci = this.prCiStatus;
    } catch (e) {
      this.fail(e, () => this.rerunPrChecks());
      throw e;
    }
  }

  /** Check out a PR's branch: the local copy if there is one, else a
   *  tracking copy of the remote branch (fetching first if needed). */
  async checkoutPr(pr: PullRequest): Promise<string> {
    const src = pr.sourceBranch;
    if (this.status?.branch === src) return src;
    if (this.branches.some((b) => !b.isRemote && b.shorthand === src)) {
      await this.checkout(src);
      return src;
    }
    const remote = () =>
      this.branches.find(
        (b) => b.isRemote && b.shorthand.slice(b.shorthand.indexOf('/') + 1) === src,
      );
    if (!remote()) await this.fetch();
    const r = remote();
    if (!r) {
      this.fail({
        code: 'REFUSED',
        message: `Couldn't find ${src} on the remote. It may be on someone's fork.`,
      });
      throw new Error(this.error ?? '');
    }
    return this.switchToRemoteBranch(r.shorthand);
  }

  createPr(
    title: string,
    body: string,
    source: string,
    target: string,
    draft = false,
  ): Promise<PullRequest> {
    return forge.createPr(this.path, title, body, source, target, draft);
  }

  /** The New pull request dialog: `source` into `target` (open while set). */
  newPr = $state<{ source: string; target: string; remote: string } | null>(null);

  /** Open the New pull request dialog for `source` (the current branch when
   *  not given) into `target` (main when not known). */
  openNewPr(source?: string | null, target?: string | null, remote?: string | null): boolean {
    const branch = source ?? this.status?.branch ?? null;
    if (!branch) return false;
    this.newPr = {
      source: branch,
      target: target ?? this.remoteOverview?.base ?? 'main',
      remote: remote ?? this.syncRemote,
    };
    return true;
  }

  // ── Background notifications ──────────────────────────────────────────────

  notificationsEnabled = $state(true);

  async loadNotificationOptin(): Promise<void> {
    try {
      this.notificationsEnabled = await notify.getNotificationOptin(this.path);
    } catch {
      this.notificationsEnabled = true;
    }
  }

  async setNotifications(enabled: boolean): Promise<void> {
    this.notificationsEnabled = enabled;
    await notify.setNotificationOptin(this.path, enabled);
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

/** The store for a repository that's open, or null: never makes one. For
 *  everything that follows a repository (the menu bar, background events, a
 *  late reply) rather than opens it, so a closed repository's store isn't
 *  quietly made again. */
export function peekRepo(path: string): RepoStore | null {
  return stores.get(path) ?? null;
}

/** Drop a repo's store when its tab closes. */
export function disposeRepo(path: string): void {
  stores.delete(path);
}

/** Refresh an already-open repo's store (no-op if not open). Used by the
 *  file-watcher `repo-changed` event so background changes update the tab:
 *  `refs` when refs/HEAD/config changed, else just files and the index. */
export function refreshRepoIfOpen(path: string, refs = true): void {
  stores.get(path)?.requestRefresh(refs ? 'all' : 'files');
}

/** Test-only: clear all cached stores. */
export function __resetRepoStores(): void {
  stores.clear();
}

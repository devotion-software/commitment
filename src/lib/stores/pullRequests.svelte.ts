import { describeError } from '$lib/errors';
import type { RepoStore } from './repo.svelte';
import type {
  AppError,
  CiStatus,
  FileDiff,
  PrDetails,
  PullRequest,
  Review,
  ReviewComment,
} from '$lib/types';
import * as git from '$lib/commands/git';
import * as forge from '$lib/commands/forge';

/** How long a pull request's cached details count as fresh. */
const PR_FRESH_MS = 30_000;
/** Pull requests whose details (diff included) are kept to show again at once. */
export const PR_CACHE_MAX = 12;

function errorMessage(e: unknown): string {
  return describeError(e).message;
}

/**
 * A repository's pull requests (merge requests): the open list, merged and
 * closed on demand, the selected one with its comments, reviews, checks and
 * diffs, and the actions on them. Owned by its RepoStore (`repo.prs`), whose
 * path, errors, busy state and status it shares.
 */
export class PullRequestStore {
  readonly repo: RepoStore;

  constructor(repo: RepoStore) {
    this.repo = repo;
  }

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

  // ── Forge (PR/MR/CI) ──────────────────────────────────────────────────────

  /** True once a PR fetch has been attempted (success or failure), so the UI's
   *  auto-load effect fires exactly once rather than looping on an empty/failed
   *  result. */
  prLoaded = $state(false);

  /** No account is linked for this repo's forge, so its pull requests can't
   *  be fetched (the Pull requests view offers to link one). */
  prNeedsAccount = $state(false);

  async loadPullRequests(): Promise<void> {
    if (!this.repo.hasForge) return;
    const latest = this.repo.ticket('pullRequests');
    this.prLoading = true;
    try {
      const prs = await forge.listPullRequests(this.repo.path);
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
      } else if (this.repo.view === 'prs') {
        // Elsewhere it's a background load for the count: stay quiet.
        this.repo.fail(e, () => this.loadPullRequests());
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
      const page = await forge.listPullRequestPage(this.repo.path, state, query);
      if (token !== this.#prOtherToken[state]) return;
      this.prOther = { ...this.prOther, [state]: page.items };
      this.prOtherNext = { ...this.prOtherNext, [state]: page.next };
    } catch (e) {
      if (token !== this.#prOtherToken[state]) return;
      this.repo.fail(e, () => this.loadPrState(state, query));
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
        this.repo.path,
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
      if (token === this.#prOtherToken[state]) this.repo.fail(e, () => this.loadMorePrs(state));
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
          (async () => forge.getCiStatus(this.repo.path, pr.headSha ?? pr.sourceBranch))().catch(
            () => null,
          ),
          (async () => forge.getPrDetails(this.repo.path, pr.number))().catch(() => null),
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
          .getCiStatus(this.repo.path, pr.headSha ?? pr.sourceBranch)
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
        forge.getPrComments(this.repo.path, pr.number),
        forge.getCiStatus(this.repo.path, pr.headSha ?? pr.sourceBranch).catch(() => null),
        forge.getPrDiff(this.repo.path, pr.number).catch(() => []),
        (async () => forge.getPrReviews(this.repo.path, pr.number))().catch(() => []),
        (async () => forge.getPrDetails(this.repo.path, pr.number))().catch(() => null),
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
      if (!cached) this.repo.fail(e, () => this.selectPr(pr));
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
    this.repo.error = null;
    try {
      await forge.postPrComment(this.repo.path, number, body);
      this.prComments = await forge.getPrComments(this.repo.path, number);
      const cached = this.prCache.get(number);
      if (cached) cached.comments = this.prComments;
    } catch (e) {
      this.repo.fail(e);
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
    await this.repo.mutate(async () => {
      await forge.mergePr(this.repo.path, pr.number, method);
      this.closePr();
      if (deleteBranch && this.canDeletePrBranch(pr)) {
        const src = pr.sourceBranch;
        const remote = this.repo.syncRemote;
        const tracking = this.repo.branches.find(
          (b) => b.isRemote && b.shorthand === `${remote}/${src}`,
        );
        try {
          await git.deleteRemoteBranch(this.repo.path, remote, src);
          out.deleted.push(`${remote}/${src}`);
        } catch (e) {
          out.kept.push(`${remote}/${src} (${errorMessage(e)})`);
        }
        const local = this.repo.branches.find((b) => !b.isRemote && b.shorthand === src);
        if (local) {
          if (local.isHead || this.repo.status?.branch === src) {
            out.kept.push(`${src} (checked out)`);
          } else if (tracking && local.targetOid !== tracking.targetOid) {
            out.kept.push(`${src} (has commits that weren't in the pull request)`);
          } else {
            try {
              await git.deleteBranch(this.repo.path, src);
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
      const d = await forge.getPrDetails(this.repo.path, number);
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
      await forge.resolvePrThread(this.repo.path, pr.number, threadId, resolved);
      await this.refreshPrDetails(pr.number);
    } catch (e) {
      this.repo.fail(e);
      throw e;
    }
  }

  async replyPrThread(threadId: string, body: string): Promise<void> {
    const pr = this.selectedPr;
    if (!pr) return;
    try {
      await forge.replyPrThread(this.repo.path, pr.number, threadId, body);
      await this.refreshPrDetails(pr.number);
    } catch (e) {
      this.repo.fail(e);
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
    this.repo.error = null;
    try {
      await fn(pr.number);
    } catch (e) {
      this.repo.fail(e);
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
        this.prReviews = await forge.getPrReviews(this.repo.path, pr.number);
      } catch {
        // Keep what's shown.
      }
    }
    void this.loadPullRequests().catch(() => {});
  }

  /** Approve the selected pull request, ask for changes, or comment, as a review. */
  submitPrReview(verdict: import('$lib/types').ReviewVerdict, body: string): Promise<void> {
    return this.#prAction((n) => forge.submitPrReview(this.repo.path, n, verdict, body));
  }

  /** Close a pull request (the selected one) without merging, or reopen it. */
  setPrOpen(open: boolean, pr: PullRequest | null = this.selectedPr): Promise<void> {
    return this.#prAction(
      (n) => forge.setPrOpen(this.repo.path, n, open),
      { state: open ? 'open' : 'closed' },
      pr,
    );
  }

  /** Take the selected pull request out of draft. */
  markPrReady(): Promise<void> {
    return this.#prAction((n) => forge.markPrReady(this.repo.path, n), { draft: false });
  }

  /** Merge the selected pull request by itself once its checks pass, or stop that. */
  setPrAutoMerge(method: import('$lib/types').MergeMethod, on: boolean): Promise<void> {
    return this.#prAction((n) => forge.setPrAutoMerge(this.repo.path, n, method, on));
  }

  async requestPrReview(reviewers: string[]): Promise<void> {
    const pr = this.selectedPr;
    if (!pr || !reviewers.length) return;
    try {
      await forge.requestPrReview(this.repo.path, pr.number, reviewers);
      const add = reviewers.filter((r) => !pr.requestedReviewers.includes(r));
      const next = { ...pr, requestedReviewers: [...pr.requestedReviewers, ...add] };
      this.selectedPr = next;
      this.pullRequests = this.pullRequests.map((p) => (p.number === pr.number ? next : p));
    } catch (e) {
      this.repo.fail(e);
      throw e;
    }
  }

  async rerunPrChecks(): Promise<void> {
    const pr = this.selectedPr;
    if (!pr) return;
    try {
      await forge.rerunPrChecks(this.repo.path, pr.number, pr.sourceBranch);
      this.prCiStatus = await forge
        .getCiStatus(this.repo.path, pr.headSha ?? pr.sourceBranch)
        .catch(() => this.prCiStatus);
      const cached = this.prCache.get(pr.number);
      if (cached) cached.ci = this.prCiStatus;
    } catch (e) {
      this.repo.fail(e, () => this.rerunPrChecks());
      throw e;
    }
  }

  /** Check out a PR's branch: the local copy if there is one, else a
   *  tracking copy of the remote branch (fetching first if needed). */
  async checkoutPr(pr: PullRequest): Promise<string> {
    const src = pr.sourceBranch;
    if (this.repo.status?.branch === src) return src;
    if (this.repo.branches.some((b) => !b.isRemote && b.shorthand === src)) {
      await this.repo.checkout(src);
      return src;
    }
    const remote = () =>
      this.repo.branches.find(
        (b) => b.isRemote && b.shorthand.slice(b.shorthand.indexOf('/') + 1) === src,
      );
    if (!remote()) await this.repo.fetch();
    const r = remote();
    if (!r) {
      this.repo.fail({
        code: 'REFUSED',
        message: `Couldn't find ${src} on the remote. It may be on someone's fork.`,
      });
      throw new Error(this.repo.error ?? '');
    }
    return this.repo.switchToRemoteBranch(r.shorthand);
  }

  createPr(
    title: string,
    body: string,
    source: string,
    target: string,
    draft = false,
  ): Promise<PullRequest> {
    return forge.createPr(this.repo.path, title, body, source, target, draft);
  }

  /** The New pull request dialog: `source` into `target` (open while set). */
  newPr = $state<{ source: string; target: string; remote: string } | null>(null);

  /** Open the New pull request dialog for `source` (the current branch when
   *  not given) into `target` (main when not known). */
  openNewPr(source?: string | null, target?: string | null, remote?: string | null): boolean {
    const branch = source ?? this.repo.status?.branch ?? null;
    if (!branch) return false;
    this.newPr = {
      source: branch,
      target: target ?? this.repo.remoteOverview?.base ?? 'main',
      remote: remote ?? this.repo.syncRemote,
    };
    return true;
  }
}

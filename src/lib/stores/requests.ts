/**
 * Requests to a view from outside it: the keymap, the palette, the menu, the
 * branch menu. Each view does the thing itself (it owns the selection, the
 * toasts, the dialogs), so the page sends it a request instead of acting.
 *
 * One typed channel per repository, in place of a counter per request. A
 * request sent just before its view shows up (the page switches view, then
 * sends) is held briefly and handed over when the view starts listening; one
 * older than that is dropped, so a stale request never fires on a later
 * visit.
 */

export type HistoryRequest =
  'revert' | 'copy-to-branch' | 'copy-sha' | 'file-history' | 'open-file';
/** `rebase`: onto the selected branch (else the base); `rebase-base`: onto
 *  the base branch, whatever is selected. */
export type BranchRequest =
  'merge' | 'push' | 'open-pr' | 'copy-name' | 'clean-up' | 'rebase' | 'rebase-base' | 'compare';
export type ChangesRequest = 'stage-all' | 'unstage-all' | 'discard-all';

/** What each view can be asked, by name. */
export interface RequestMap {
  /** History: a commit action on the selected commit. */
  history: HistoryRequest;
  /** Branches: an action on the selected branch. */
  branches: BranchRequest;
  /** Changes: move or discard every file, keeping the keyboard on the list. */
  changes: ChangesRequest;
  /** The commit box: commit what's staged, or stage everything first. */
  commit: 'staged' | 'all';
  /** Pull requests: start a new one. */
  'new-pr': true;
  /** Stashes: make a branch from the selected stash. */
  'stash-branch': true;
}
export type RequestTarget = keyof RequestMap;
type Handler<K extends RequestTarget> = (request: RequestMap[K]) => void;

/** How long a request waits for its view to start listening. */
export const HOLD_MS = 1000;

export class Requests {
  #handlers = new Map<RequestTarget, Set<Handler<RequestTarget>>>();
  #held = new Map<RequestTarget, { request: unknown; at: number }>();
  #now: () => number;

  constructor(now: () => number = () => Date.now()) {
    this.#now = now;
  }

  /** Ask `to`'s view; held briefly if it isn't listening yet. */
  send<K extends RequestTarget>(to: K, request: RequestMap[K]): void {
    const handlers = this.#handlers.get(to);
    if (handlers?.size) {
      for (const h of [...handlers]) (h as Handler<K>)(request);
      return;
    }
    this.#held.set(to, { request, at: this.#now() });
  }

  /** Listen for requests to `to`; returns the way to stop (hand it back from
   *  an `$effect`). A request held for it arrives on the next microtask, out
   *  of the effect that subscribed (so the handler's reads aren't tracked). */
  on<K extends RequestTarget>(to: K, handler: Handler<K>): () => void {
    let set = this.#handlers.get(to);
    if (!set) this.#handlers.set(to, (set = new Set()));
    set.add(handler as Handler<RequestTarget>);
    const held = this.#held.get(to);
    if (held) {
      this.#held.delete(to);
      if (this.#now() - held.at <= HOLD_MS)
        queueMicrotask(() => {
          if (set.has(handler as Handler<RequestTarget>)) handler(held.request as RequestMap[K]);
        });
    }
    return () => set.delete(handler as Handler<RequestTarget>);
  }
}

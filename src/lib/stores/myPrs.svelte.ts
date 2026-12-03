import type { MyPullRequests } from '$lib/types';
import { myPullRequests } from '$lib/commands/forge';

function errorMessage(e: unknown): string {
  if (e && typeof e === 'object' && 'message' in e)
    return String((e as { message: unknown }).message);
  return String(e);
}

/** My pull requests across every saved repository: kept between visits to the
 *  page, refreshed on each one. */
class MyPrsStore {
  data = $state<MyPullRequests | null>(null);
  loading = $state(false);
  error = $state<string | null>(null);
  /** Unix seconds of the last successful load. */
  loadedAt = $state<number | null>(null);

  #busy = false;

  /** `quiet`: a background refresh — no "checking" note, and a failure keeps
   *  what's shown rather than putting up an error. */
  async load(quiet = false): Promise<void> {
    if (this.#busy) return;
    this.#busy = true;
    if (!quiet) {
      this.loading = true;
      this.error = null;
    }
    try {
      this.data = await myPullRequests();
      this.loadedAt = Math.floor(Date.now() / 1000);
    } catch (e) {
      if (!quiet) this.error = errorMessage(e);
    } finally {
      this.#busy = false;
      this.loading = false;
    }
  }
}

let singleton: MyPrsStore | null = null;
export function useMyPrs(): MyPrsStore {
  if (!singleton) singleton = new MyPrsStore();
  return singleton;
}
export function __resetMyPrs(): void {
  singleton = null;
}

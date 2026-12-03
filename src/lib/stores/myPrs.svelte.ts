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

  async load(): Promise<void> {
    if (this.loading) return;
    this.loading = true;
    this.error = null;
    try {
      this.data = await myPullRequests();
      this.loadedAt = Math.floor(Date.now() / 1000);
    } catch (e) {
      this.error = errorMessage(e);
    } finally {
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

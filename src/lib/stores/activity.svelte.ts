/**
 * Activity store — counts the backend calls in flight so the app can show a
 * single loading bar under the title bar whenever anything is loading. Every
 * Tauri command goes through `invoke` in `$lib/commands/invoke`, which calls
 * `begin()` / `end()` around it.
 */

import { untrack } from 'svelte';

/** Calls shorter than this never show the bar, so quick reads don't flicker it. */
export const SHOW_DELAY_MS = 150;

export class ActivityStore {
  /** Calls in flight right now. */
  pending = $state(0);
  /** True once something has been loading for at least SHOW_DELAY_MS. */
  visible = $state(false);
  #timer: ReturnType<typeof setTimeout> | null = null;

  // Both run untracked: a call started from inside an effect must not make
  // that effect depend on (and re-run with) the counter it bumps.
  begin(): void {
    untrack(() => this.#begin());
  }

  end(): void {
    untrack(() => this.#end());
  }

  #begin(): void {
    this.pending++;
    if (this.pending === 1 && !this.visible && !this.#timer) {
      this.#timer = setTimeout(() => {
        this.#timer = null;
        if (this.pending > 0) this.visible = true;
      }, SHOW_DELAY_MS);
    }
  }

  #end(): void {
    this.pending = Math.max(0, this.pending - 1);
    if (this.pending === 0) {
      if (this.#timer) clearTimeout(this.#timer);
      this.#timer = null;
      this.visible = false;
    }
  }

  /** Run `work`, counting it as activity until it settles. */
  async track<T>(work: () => Promise<T>): Promise<T> {
    this.begin();
    try {
      return await work();
    } finally {
      this.end();
    }
  }
}

let singleton: ActivityStore | null = null;

/** Shared app-wide activity store. */
export function useActivity(): ActivityStore {
  if (!singleton) singleton = new ActivityStore();
  return singleton;
}

/** Test-only: reset the singleton between cases. */
export function __resetActivityStore(): void {
  singleton = null;
}

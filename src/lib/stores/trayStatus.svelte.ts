import { setTrayStatus, type TrayRepo } from '$lib/commands/tray';
import type { RepoStatus } from '$lib/types';
import { peekRepo } from './repo.svelte';

/** What the menu bar shows for `path` in its current `status`. */
export function trayInfo(path: string, st: RepoStatus): TrayRepo {
  return {
    path,
    name:
      path
        .replace(/[\\/]+$/, '')
        .split(/[\\/]/)
        .pop() ?? path,
    branch: st.detached ? null : st.branch,
    upstream: st.upstream,
    ahead: st.ahead,
    behind: st.behind,
  };
}

/**
 * Keep the menu bar's ↑push ↓pull in step with the open repository. Call
 * during component setup.
 *
 * The store is looked up in a `$derived`, not in the effect: right after a
 * project switch the lookup creates the store, and an effect doesn't depend
 * on state it created itself, so it never saw the status arrive.
 */
export function trackTrayStatus(activePath: () => string | null): void {
  const repo = $derived.by(() => {
    const path = activePath();
    return path ? peekRepo(path) : null;
  });
  let last = '';
  $effect(() => {
    const st = repo?.status ?? null;
    const info = repo && st ? trayInfo(repo.path, st) : null;
    // Only when it changed (the status refreshes on every file save).
    const key = JSON.stringify(info);
    if (key === last) return;
    last = key;
    setTrayStatus(info).catch(() => {
      // No backend (browser preview, tests).
    });
  });
}

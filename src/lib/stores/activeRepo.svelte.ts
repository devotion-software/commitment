import type { RepoTab } from '$lib/types';
import { useRepo } from './repo.svelte';

/** Derive a display name from a repository path (its basename). */
export function repoNameFromPath(path: string): string {
  const trimmed = path.replace(/[/\\]+$/, '');
  const parts = trimmed.split(/[/\\]/);
  return parts[parts.length - 1] || trimmed || path;
}

/** The repository this window shows: one at a time, or none (the
 *  Repositories page with nothing open). */
export class ActiveRepoStore {
  repo = $state<RepoTab | null>(null);

  /** Show `path`. Returns the repository it replaces, if any, for the caller
   *  to close. */
  open(path: string): RepoTab | null {
    if (this.repo?.path === path) return null;
    // Its store exists before anything follows the open repository, so
    // followers only look it up (peekRepo) and never make one.
    useRepo(path);
    const previous = this.repo;
    this.repo = { path, name: repoNameFromPath(path) };
    return previous;
  }

  /** Show nothing; returns what was shown. */
  close(): RepoTab | null {
    const previous = this.repo;
    this.repo = null;
    return previous;
  }

  /** For session persistence. The saved shape still holds a list (from when a
   *  window had tabs), so older sessions keep restoring. */
  snapshot(): { tabs: { path: string; name: string }[]; activePath: string | null } {
    const r = this.repo;
    return { tabs: r ? [{ path: r.path, name: r.name }] : [], activePath: r?.path ?? null };
  }
}

let singleton: ActiveRepoStore | null = null;

export function useActiveRepo(): ActiveRepoStore {
  if (!singleton) singleton = new ActiveRepoStore();
  return singleton;
}

/** Test-only: reset the singleton between cases. */
export function __resetActiveRepoStore(): void {
  singleton = null;
}

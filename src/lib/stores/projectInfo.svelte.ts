import { describeError } from '$lib/errors';
import {
  fetch as gitFetch,
  pull as gitPull,
  push as gitPush,
  pushBranch as gitPushBranch,
  projectInfo,
  projectLineCounts,
  type PullOutcome,
} from '$lib/commands/git';
import type { LineCounts, ProjectInfo } from '$lib/types';

/** One cached fetch: the last value, the last error, and whether one is running. */
export interface Loadable<T> {
  value: T | null;
  error: string | null;
  loading: boolean;
}

/** The remote an upstream like `origin/main` belongs to: the longest remote
 *  name it starts with (remote names may hold a slash), else its first part. */
export function upstreamRemote(upstream: string, remotes: string[]): string {
  const match = remotes
    .filter((r) => upstream.startsWith(`${r}/`))
    .sort((a, b) => b.length - a.length)[0];
  return match ?? upstream.split('/')[0];
}

/** A failure said plainly (see describeError). */
export function errorText(e: unknown): string {
  return describeError(e).message;
}

/**
 * Per-project overview for the full-size projects page: status, remotes and
 * committers (cheap, refreshed whenever the page is shown) and line counts
 * (reads every tracked file, so fetched once and refreshed only on request).
 * Keyed by project path; shared so switching panels keeps what was loaded.
 */
export class ProjectInfoStore {
  info = $state<Record<string, Loadable<ProjectInfo>>>({});
  lines = $state<Record<string, Loadable<LineCounts>>>({});
  /** Repositories being fetched from the Repos page. */
  fetching = $state<Record<string, boolean>>({});
  /** Repositories being pulled from the Repos page. */
  pulling = $state<Record<string, boolean>>({});
  /** Repositories being pushed from the Repos page. */
  pushing = $state<Record<string, boolean>>({});
  /** What the line counts were taken at (HEAD + uncommitted file count). */
  private linesKey: Record<string, string> = {};

  /** Fetch the overview for `path` (again, if it's already loaded), then
   *  recount lines if HEAD or the uncommitted files changed since the last
   *  count (SPEC §8: cached by HEAD, refreshed when the repo changes). */
  async loadInfo(path: string): Promise<void> {
    await this.fetch(this.info, path, () => projectInfo(path));
    const i = this.info[path]?.value;
    if (!i) return;
    const key = `${i.headOid ?? ''}:${i.staged}:${i.modified}:${i.untracked}`;
    if (this.linesKey[path] !== undefined && this.linesKey[path] !== key) {
      this.linesKey[path] = key;
      await this.loadLines(path, true);
    } else {
      this.linesKey[path] = key;
    }
  }

  /** Fetch line counts for `path`; skipped when already loaded unless `force`. */
  async loadLines(path: string, force = false): Promise<void> {
    if (!force && this.lines[path]?.value) return;
    await this.fetch(this.lines, path, () => projectLineCounts(path));
  }

  /** Refresh the overview of every project; count lines for new ones and
   *  recount any whose HEAD or working tree changed. */
  refreshAll(paths: string[]): void {
    // A few repos at a time: each reads its working tree (and line counts
    // read every tracked file), so all at once would swamp the disk.
    const queue = [...paths];
    const worker = async () => {
      for (let p = queue.shift(); p !== undefined; p = queue.shift()) {
        await Promise.all([this.loadLines(p), this.loadInfo(p)]);
      }
    };
    for (let i = 0; i < Math.min(3, queue.length); i += 1) void worker();
  }

  /** Fetch every remote of the repository at `path` (without opening it),
   *  then refresh its overview. Resolves to an error message, or null. A
   *  repository with no remotes has nothing to fetch: null. */
  async fetchRepo(path: string): Promise<string | null> {
    if (this.fetching[path] || this.pulling[path]) return null;
    this.fetching[path] = true;
    try {
      if (!this.info[path]?.value) await this.loadInfo(path);
      const remotes = this.info[path]?.value?.remotes ?? [];
      let failed: string | null = null;
      for (const r of remotes) {
        try {
          await gitFetch(path, r.name);
        } catch (e) {
          failed ??= `${r.name}: ${errorText(e)}`;
        }
      }
      await this.loadInfo(path);
      return failed;
    } finally {
      this.fetching[path] = false;
    }
  }

  /** Pull the current branch of the repository at `path` (without opening it)
   *  from its upstream, then refresh its overview. Resolves to the outcome;
   *  throws when it can't pull (no upstream, detached, a pull that would
   *  overwrite uncommitted edits, …). */
  async pullRepo(path: string): Promise<PullOutcome> {
    if (this.fetching[path] || this.pulling[path] || this.pushing[path])
      throw new Error('Already fetching');
    this.pulling[path] = true;
    try {
      if (!this.info[path]?.value) await this.loadInfo(path);
      const i = this.info[path]?.value;
      if (!i?.upstream)
        throw new Error(
          i?.branch ? `${i.branch} isn't tracking a remote branch` : 'Not on a branch',
        );
      const remote = upstreamRemote(
        i.upstream,
        i.remotes.map((r) => r.name),
      );
      return await gitPull(path, remote);
    } finally {
      this.pulling[path] = false;
      await this.loadInfo(path);
    }
  }

  /** Push the current branch of the repository at `path` (without opening
   *  it) to its upstream; a branch that tracks nothing is published to
   *  `origin` (else the first remote) and tracks it from then on. Resolves
   *  to the remote it went to; throws when it can't (no remote, detached,
   *  rejected because the remote has commits it hasn't, …). */
  async pushRepo(path: string): Promise<{ remote: string; published: boolean }> {
    if (this.fetching[path] || this.pulling[path] || this.pushing[path])
      throw new Error('Already busy');
    this.pushing[path] = true;
    try {
      if (!this.info[path]?.value) await this.loadInfo(path);
      const i = this.info[path]?.value;
      if (!i?.branch) throw new Error('Not on a branch');
      const names = i.remotes.map((r) => r.name);
      if (i.upstream) {
        const remote = upstreamRemote(i.upstream, names);
        await gitPush(path, remote);
        return { remote, published: false };
      }
      const remote = names.includes('origin') ? 'origin' : names[0];
      if (!remote) throw new Error('It has no remote to push to');
      await gitPushBranch(path, remote, i.branch);
      return { remote, published: true };
    } finally {
      this.pushing[path] = false;
      await this.loadInfo(path);
    }
  }

  /** Fetch several repositories, a few at a time. Resolves to the ones that
   *  failed, with why. */
  async fetchRepos(paths: string[]): Promise<{ path: string; message: string }[]> {
    const queue = [...paths];
    const failed: { path: string; message: string }[] = [];
    const worker = async () => {
      for (let p = queue.shift(); p !== undefined; p = queue.shift()) {
        const message = await this.fetchRepo(p);
        if (message) failed.push({ path: p, message });
      }
    };
    await Promise.all(Array.from({ length: Math.min(4, queue.length) }, worker));
    return failed;
  }

  private async fetch<T>(
    map: Record<string, Loadable<T>>,
    path: string,
    load: () => Promise<T>,
  ): Promise<void> {
    if (map[path]?.loading) return;
    // Keep the previous value on screen while it reloads.
    map[path] = { value: map[path]?.value ?? null, error: null, loading: true };
    try {
      const value = await load();
      map[path] = { value, error: null, loading: false };
    } catch (e) {
      map[path] = { value: null, error: errorText(e), loading: false };
    }
  }
}

let singleton: ProjectInfoStore | null = null;

/** Shared project-overview store. */
export function useProjectInfo(): ProjectInfoStore {
  if (!singleton) singleton = new ProjectInfoStore();
  return singleton;
}

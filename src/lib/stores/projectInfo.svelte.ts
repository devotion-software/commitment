import { projectInfo, projectLineCounts } from '$lib/commands/git';
import type { LineCounts, ProjectInfo } from '$lib/types';

/** One cached fetch: the last value, the last error, and whether one is running. */
export interface Loadable<T> {
  value: T | null;
  error: string | null;
  loading: boolean;
}

function errorText(e: unknown): string {
  if (e && typeof e === 'object' && 'message' in e)
    return String((e as { message: unknown }).message);
  return String(e);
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

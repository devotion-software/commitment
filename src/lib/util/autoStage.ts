import type { RepoStatus } from '$lib/types';

/**
 * New files are staged as they appear, but only while nothing is staged: once
 * some files are staged, the commit is being picked by hand and a new file
 * stays out of it.
 *
 * `known` holds every new file seen so far in this repository (null before the
 * first status: the files there on opening are left as they are). A file is
 * staged once, when it first appears; unstaging it afterwards sticks.
 *
 * Returns the files to stage and the updated `known` set.
 */
export function newFilesToStage(
  known: Set<string> | null,
  status: RepoStatus,
  operationClean: boolean,
): { stage: string[]; known: Set<string> } {
  const fresh = status.unstaged.filter((e) => e.status === 'new').map((e) => e.path);
  const stagedNew = status.staged.filter((e) => e.status === 'new').map((e) => e.path);
  const next = new Set(known ?? []);
  for (const p of stagedNew) next.add(p);
  if (known === null) {
    for (const p of fresh) next.add(p);
    return { stage: [], known: next };
  }
  const appeared = fresh.filter((p) => !known.has(p));
  for (const p of appeared) next.add(p);
  const stage = operationClean && status.staged.length === 0 ? appeared : [];
  return { stage, known: next };
}

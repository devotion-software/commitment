/**
 * Lets a view open another repository in this window (e.g. a worktree)
 * without knowing how the page opens one. The page provides it; a component
 * rendered on its own (tests) gets undefined and hides its "Open" actions.
 */
import { getContext, setContext } from 'svelte';

export const OPEN_REPO_KEY = Symbol('open-repo');

export type OpenRepoFn = (_path: string) => Promise<void>;

export function provideOpenRepo(fn: OpenRepoFn): void {
  setContext(OPEN_REPO_KEY, fn);
}

export function useOpenRepo(): OpenRepoFn | undefined {
  return getContext<OpenRepoFn | undefined>(OPEN_REPO_KEY);
}

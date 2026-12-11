import { describe, it, expect, beforeEach } from 'vitest';
import {
  ActiveRepoStore,
  repoNameFromPath,
  useActiveRepo,
  __resetActiveRepoStore,
} from './activeRepo.svelte';

describe('repoNameFromPath', () => {
  it('extracts the basename', () => {
    expect(repoNameFromPath('/Users/me/code/commitment')).toBe('commitment');
  });

  it('handles trailing slashes', () => {
    expect(repoNameFromPath('/Users/me/code/commitment/')).toBe('commitment');
  });

  it('handles Windows paths', () => {
    expect(repoNameFromPath('C:\\Users\\me\\repo')).toBe('repo');
  });
});

describe('ActiveRepoStore', () => {
  let store: ActiveRepoStore;

  beforeEach(() => {
    __resetActiveRepoStore();
    store = new ActiveRepoStore();
  });

  it('starts with nothing open', () => {
    expect(store.repo).toBeNull();
    expect(store.snapshot()).toEqual({ tabs: [], activePath: null });
  });

  it('opens one repository at a time, handing back the one it replaces', () => {
    expect(store.open('/r/alpha')).toBeNull();
    expect(store.repo).toEqual({ path: '/r/alpha', name: 'alpha' });
    expect(store.open('/r/alpha')).toBeNull();
    expect(store.open('/r/beta')).toEqual({ path: '/r/alpha', name: 'alpha' });
    expect(store.snapshot()).toEqual({
      tabs: [{ path: '/r/beta', name: 'beta' }],
      activePath: '/r/beta',
    });
  });

  it('close shows nothing and hands back what was open', () => {
    store.open('/r/alpha');
    expect(store.close()?.path).toBe('/r/alpha');
    expect(store.repo).toBeNull();
    expect(store.close()).toBeNull();
  });

  it('useActiveRepo returns one store until reset', () => {
    expect(useActiveRepo()).toBe(useActiveRepo());
  });
});

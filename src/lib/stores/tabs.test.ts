import { describe, it, expect, beforeEach } from 'vitest';
import { TabsStore, repoNameFromPath, useTabs, __resetTabsStore } from './tabs.svelte';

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

describe('TabsStore', () => {
  let store: TabsStore;

  beforeEach(() => {
    __resetTabsStore();
    store = new TabsStore();
  });

  it('starts empty with no active tab', () => {
    expect(store.tabs).toHaveLength(0);
    expect(store.active).toBeNull();
  });

  it('opens a repo and makes it active', () => {
    const tab = store.open('/repos/alpha');
    expect(store.tabs).toHaveLength(1);
    expect(store.activeId).toBe(tab.id);
    expect(store.active?.name).toBe('alpha');
  });

  it('focuses an already-open repo instead of duplicating', () => {
    const first = store.open('/repos/alpha');
    store.open('/repos/beta');
    const again = store.open('/repos/alpha');
    expect(store.tabs).toHaveLength(2);
    expect(again.id).toBe(first.id);
    expect(store.activeId).toBe(first.id);
  });

  it('closes the active tab and focuses the neighbour', () => {
    store.open('/repos/alpha');
    const beta = store.open('/repos/beta');
    store.open('/repos/gamma');
    store.select(beta.id);

    store.close(beta.id);
    expect(store.tabs.map((t) => t.name)).toEqual(['alpha', 'gamma']);
    // The tab that shifted into beta's slot (gamma) becomes active.
    expect(store.active?.name).toBe('gamma');
  });

  it('closing a non-active tab keeps focus', () => {
    const alpha = store.open('/repos/alpha');
    const beta = store.open('/repos/beta');
    store.select(alpha.id);
    store.close(beta.id);
    expect(store.active?.id).toBe(alpha.id);
  });

  it('clears active when the last tab closes', () => {
    const alpha = store.open('/repos/alpha');
    store.close(alpha.id);
    expect(store.tabs).toHaveLength(0);
    expect(store.activeId).toBeNull();
  });

  it('selectRelative wraps around', () => {
    const a = store.open('/repos/a');
    store.open('/repos/b');
    const c = store.open('/repos/c');
    store.select(a.id);
    store.selectRelative(-1);
    expect(store.active?.id).toBe(c.id);
    store.selectRelative(1);
    expect(store.active?.id).toBe(a.id);
  });

  it('reorders tabs', () => {
    store.open('/repos/a');
    store.open('/repos/b');
    store.open('/repos/c');
    store.reorder(0, 2);
    expect(store.tabs.map((t) => t.name)).toEqual(['b', 'c', 'a']);
  });

  it('useTabs returns a stable singleton', () => {
    expect(useTabs()).toBe(useTabs());
  });

  it('snapshot captures paths, names and the active path', () => {
    store.open('/repos/alpha');
    const beta = store.open('/repos/beta');
    store.select(beta.id);
    const snap = store.snapshot();
    expect(snap.tabs).toEqual([
      { path: '/repos/alpha', name: 'alpha' },
      { path: '/repos/beta', name: 'beta' },
    ]);
    expect(snap.activePath).toBe('/repos/beta');
  });

  it('restore rebuilds tabs and focuses the active path', () => {
    store.restore(
      [
        { path: '/repos/x', name: 'x' },
        { path: '/repos/y', name: 'y' },
      ],
      '/repos/y',
    );
    expect(store.tabs.map((t) => t.name)).toEqual(['x', 'y']);
    expect(store.active?.path).toBe('/repos/y');
  });

  it('restore falls back to the first tab when active path is missing', () => {
    store.restore([{ path: '/repos/x', name: 'x' }], '/repos/gone');
    expect(store.active?.path).toBe('/repos/x');
  });

  it('snapshot of an empty workspace has a null active path', () => {
    expect(store.snapshot()).toEqual({ tabs: [], activePath: null });
  });
});

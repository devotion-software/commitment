import { describe, it, expect, beforeEach } from 'vitest';
import { SidebarSectionsStore } from './sidebarSections.svelte';

describe('SidebarSectionsStore', () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it('collapses remote branches by default and expands everything else', () => {
    const store = new SidebarSectionsStore();
    expect(store.isCollapsed('remote')).toBe(true);
    expect(store.isCollapsed('local')).toBe(false);
    expect(store.isCollapsed('stashes')).toBe(false);
  });

  it('toggles and persists collapsed state', () => {
    const a = new SidebarSectionsStore();
    a.toggle('remote');
    a.toggle('local');
    const b = new SidebarSectionsStore();
    expect(b.isCollapsed('remote')).toBe(false);
    expect(b.isCollapsed('local')).toBe(true);
  });

  it('ignores corrupt storage', () => {
    localStorage.setItem('commitment_sidebar_sections', '{not json');
    const store = new SidebarSectionsStore();
    expect(store.isCollapsed('remote')).toBe(true);
  });
});

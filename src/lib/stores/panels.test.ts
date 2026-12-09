import { describe, it, expect, beforeEach } from 'vitest';
import {
  PanelsStore,
  PANEL_CONFIG,
  FOCUS_PANELS,
  usePanels,
  __resetPanelsStore,
} from './panels.svelte';

describe('PanelsStore', () => {
  beforeEach(() => {
    localStorage.clear();
    __resetPanelsStore();
  });

  it('starts at the configured defaults', () => {
    const store = new PanelsStore();
    expect(store.widths.changes).toBe(PANEL_CONFIG.changes.default);
    expect(store.widths.history).toBe(PANEL_CONFIG.history.default);
    expect(store.details).toBe(true);
  });

  it('remembers the history commit list width', () => {
    new PanelsStore().set('history', 600);
    expect(new PanelsStore().widths.history).toBe(600);
  });

  it('clamps a set below the minimum', () => {
    const store = new PanelsStore();
    store.set('changes', 10);
    expect(store.widths.changes).toBe(PANEL_CONFIG.changes.min);
  });

  it('clamps a set above the maximum', () => {
    const store = new PanelsStore();
    store.set('changes', 9999);
    expect(store.widths.changes).toBe(PANEL_CONFIG.changes.max);
  });

  it('rounds fractional widths', () => {
    const store = new PanelsStore();
    store.set('changes', 301.6);
    expect(store.widths.changes).toBe(302);
  });

  it('persists widths across instances', () => {
    new PanelsStore().set('changes', 400);
    expect(new PanelsStore().widths.changes).toBe(400);
  });

  it('reset restores the default', () => {
    const store = new PanelsStore();
    store.set('history', 700);
    store.reset('history');
    expect(store.widths.history).toBe(PANEL_CONFIG.history.default);
  });

  it('re-clamps out-of-range persisted values on load', () => {
    localStorage.setItem('commitment_panels', JSON.stringify({ widths: { changes: 5000 } }));
    expect(new PanelsStore().widths.changes).toBe(PANEL_CONFIG.changes.max);
  });

  it('tolerates corrupt storage', () => {
    localStorage.setItem('commitment_panels', 'not json');
    expect(new PanelsStore().widths.changes).toBe(PANEL_CONFIG.changes.default);
  });

  it('migrates the legacy flat-width storage format, ignoring removed panels', () => {
    // Older builds stored just the width map, including the rail and side panel.
    localStorage.setItem(
      'commitment_panels',
      JSON.stringify({ rail: 200, sidebar: 300, changes: 260 }),
    );
    const store = new PanelsStore();
    expect(store.widths.changes).toBe(260);
    expect(Object.keys(store.widths).sort()).toEqual([
      'changes',
      'checks',
      'conflicts',
      'diff',
      'history',
      'prs',
      'stashes',
    ]);
  });

  it('toggles and persists collapsed state', () => {
    const a = new PanelsStore();
    expect(a.collapsed.changes).toBe(false);
    a.toggleCollapsed('changes');
    expect(a.collapsed.changes).toBe(true);
    // Widths survive alongside collapse state.
    a.set('history', 640);
    const b = new PanelsStore();
    expect(b.collapsed.changes).toBe(true);
    expect(b.widths.history).toBe(640);
  });

  it('setCollapsed sets an explicit value', () => {
    const store = new PanelsStore();
    store.setCollapsed('changes', true);
    expect(store.collapsed.changes).toBe(true);
    store.setCollapsed('changes', false);
    expect(store.collapsed.changes).toBe(false);
  });

  it('the details panel toggles and is remembered', () => {
    const a = new PanelsStore();
    a.toggleDetails();
    expect(a.details).toBe(false);
    expect(new PanelsStore().details).toBe(false);
    a.setDetails(true);
    expect(new PanelsStore().details).toBe(true);
  });

  it('the sidebar toggles full ⇄ compact and remembers which', () => {
    const p = new PanelsStore();
    expect(p.sidebar).toBe('full');
    p.toggleSidebar();
    expect(new PanelsStore().sidebar).toBe('compact');
    p.toggleSidebar();
    expect(new PanelsStore().sidebar).toBe('full');
  });

  it('an old hidden sidebar loads as compact (hiding is a setting now)', () => {
    localStorage.setItem('commitment_sidebar', 'hidden');
    expect(new PanelsStore().sidebar).toBe('compact');
  });

  it('an old shown/hidden sidebar setting still loads', () => {
    localStorage.setItem('commitment_sidebar', 'shown');
    expect(new PanelsStore().sidebar).toBe('full');
  });

  it('usePanels returns a stable singleton', () => {
    expect(usePanels()).toBe(usePanels());
  });
});

describe('FOCUS_PANELS', () => {
  it('each panel has its own single key', () => {
    const keys = FOCUS_PANELS.map((p) => p.key);
    expect(new Set(keys).size).toBe(keys.length);
    expect(keys).toEqual(['f', 'd']);
  });
});

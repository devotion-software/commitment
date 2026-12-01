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
    expect(store.widths.rail).toBe(PANEL_CONFIG.rail.default);
    expect(store.widths.sidebar).toBe(PANEL_CONFIG.sidebar.default);
    expect(store.widths.changes).toBe(PANEL_CONFIG.changes.default);
    expect(store.widths.history).toBe(PANEL_CONFIG.history.default);
  });

  it('remembers the history commit list width', () => {
    new PanelsStore().set('history', 600);
    expect(new PanelsStore().widths.history).toBe(600);
  });

  it('clamps a set below the minimum', () => {
    const store = new PanelsStore();
    store.set('sidebar', 10);
    expect(store.widths.sidebar).toBe(PANEL_CONFIG.sidebar.min);
  });

  it('clamps a set above the maximum', () => {
    const store = new PanelsStore();
    store.set('changes', 9999);
    expect(store.widths.changes).toBe(PANEL_CONFIG.changes.max);
  });

  it('rounds fractional widths', () => {
    const store = new PanelsStore();
    store.set('rail', 201.6);
    expect(store.widths.rail).toBe(202);
  });

  it('persists widths across instances', () => {
    const a = new PanelsStore();
    a.set('changes', 400);
    const b = new PanelsStore();
    expect(b.widths.changes).toBe(400);
  });

  it('reset restores the default', () => {
    const store = new PanelsStore();
    store.set('rail', 300);
    store.reset('rail');
    expect(store.widths.rail).toBe(PANEL_CONFIG.rail.default);
  });

  it('re-clamps out-of-range persisted values on load', () => {
    localStorage.setItem('commitment_panels', JSON.stringify({ sidebar: 5000 }));
    const store = new PanelsStore();
    expect(store.widths.sidebar).toBe(PANEL_CONFIG.sidebar.max);
  });

  it('tolerates corrupt storage', () => {
    localStorage.setItem('commitment_panels', 'not json');
    const store = new PanelsStore();
    expect(store.widths.rail).toBe(PANEL_CONFIG.rail.default);
  });

  it('migrates the legacy flat-width storage format', () => {
    // Older builds stored just the width map at this key.
    localStorage.setItem('commitment_panels', JSON.stringify({ sidebar: 300, changes: 260 }));
    const store = new PanelsStore();
    expect(store.widths.sidebar).toBe(300);
    expect(store.widths.changes).toBe(260);
    expect(store.collapsed.sidebar).toBe(false);
  });

  it('toggles and persists collapsed state', () => {
    const a = new PanelsStore();
    expect(a.collapsed.sidebar).toBe(false);
    a.toggleCollapsed('sidebar');
    expect(a.collapsed.sidebar).toBe(true);
    // Widths survive alongside collapse state.
    a.set('rail', 280);
    const b = new PanelsStore();
    expect(b.collapsed.sidebar).toBe(true);
    expect(b.widths.rail).toBe(280);
  });

  it('setCollapsed sets an explicit value', () => {
    const store = new PanelsStore();
    store.setCollapsed('rail', true);
    expect(store.collapsed.rail).toBe(true);
    store.setCollapsed('rail', false);
    expect(store.collapsed.rail).toBe(false);
  });

  it('usePanels returns a stable singleton', () => {
    expect(usePanels()).toBe(usePanels());
  });

  it('the right panel opens on a tab, and the same toggle hides it again', () => {
    const store = new PanelsStore();
    expect(store.rightTab).toBe('branches');
    store.toggleRightTab('prs');
    expect(store.rightTab).toBe('prs');
    expect(store.collapsed.sidebar).toBe(false);
    store.toggleRightTab('prs');
    expect(store.collapsed.sidebar).toBe(true);
    // From hidden, a toggle opens it on the requested tab.
    store.toggleRightTab('branches');
    expect(store.collapsed.sidebar).toBe(false);
    expect(store.rightTab).toBe('branches');
    // The tab is remembered.
    expect(new PanelsStore().rightTab).toBe('branches');
  });

  it('the rail has three states, and hiding remembers expanded vs compact', () => {
    const a = new PanelsStore();
    expect(a.railMode).toBe('expanded');
    a.setRailMode('compact');
    expect(a.railMode).toBe('compact');
    a.toggleRailHidden();
    expect(a.railMode).toBe('hidden');
    // Persisted across instances.
    expect(new PanelsStore().railMode).toBe('hidden');
    // Showing again restores compact, not expanded.
    a.toggleRailHidden();
    expect(a.railMode).toBe('compact');
    a.setRailMode('expanded');
    expect(a.collapsed.rail).toBe(false);
  });

  it('one control cycles expanded → compact → hidden → expanded', () => {
    const store = new PanelsStore();
    expect(store.railMode).toBe('expanded');
    store.cycleRailMode();
    expect(store.railMode).toBe('compact');
    store.cycleRailMode();
    expect(store.railMode).toBe('hidden');
    store.cycleRailMode();
    expect(store.railMode).toBe('expanded');
  });
});

describe('single panel mode', () => {
  beforeEach(() => {
    localStorage.clear();
    __resetPanelsStore();
  });

  it('is off by default and remembers the chosen panel', () => {
    const p = usePanels();
    expect(p.singlePanel).toBe(false);
    p.setSinglePanel(true);
    p.showPanel('diff');
    __resetPanelsStore();
    const again = usePanels();
    expect(again.singlePanel).toBe(true);
    expect(again.panel).toBe('diff');
  });

  it('reveals hidden panels when jumping outside single panel mode', () => {
    const p = usePanels();
    p.setRailMode('hidden');
    p.setCollapsed('sidebar', true);
    p.showPanel('projects');
    expect(p.railMode).toBe('expanded');
    p.showPanel('prs');
    expect(p.collapsed.sidebar).toBe(false);
    expect(p.rightTab).toBe('prs');
  });

  it('History is its own panel on h, and is remembered', () => {
    expect(FOCUS_PANELS.find((f) => f.key === 'h')?.id).toBe('history');
    expect(new Set(FOCUS_PANELS.map((f) => f.key)).size).toBe(FOCUS_PANELS.length);
    const p = usePanels();
    p.setSinglePanel(true);
    p.showPanel('history');
    __resetPanelsStore();
    expect(usePanels().panel).toBe('history');
  });

  it('leaves the layout alone in single panel mode', () => {
    const p = usePanels();
    p.setSinglePanel(true);
    p.setCollapsed('sidebar', true);
    p.showPanel('branches');
    expect(p.panel).toBe('branches');
    expect(p.collapsed.sidebar).toBe(true);
  });
});

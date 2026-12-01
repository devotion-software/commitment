import { describe, it, expect, beforeEach } from 'vitest';
import { PanelsStore, PANEL_CONFIG, usePanels, __resetPanelsStore } from './panels.svelte';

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
    expect(store.widths.pr).toBe(PANEL_CONFIG.pr.default);
  });

  it('clamps a set below the minimum', () => {
    const store = new PanelsStore();
    store.set('sidebar', 10);
    expect(store.widths.sidebar).toBe(PANEL_CONFIG.sidebar.min);
  });

  it('clamps a set above the maximum', () => {
    const store = new PanelsStore();
    store.set('pr', 9999);
    expect(store.widths.pr).toBe(PANEL_CONFIG.pr.max);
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
    localStorage.setItem('commitment_panels', JSON.stringify({ sidebar: 300, pr: 260 }));
    const store = new PanelsStore();
    expect(store.widths.sidebar).toBe(300);
    expect(store.widths.pr).toBe(260);
    expect(store.collapsed.sidebar).toBe(false);
  });

  it('toggles and persists collapsed state', () => {
    const a = new PanelsStore();
    // The PR panel starts hidden by default.
    expect(a.collapsed.pr).toBe(true);
    a.toggleCollapsed('pr');
    expect(a.collapsed.pr).toBe(false);
    // Widths survive alongside collapse state.
    a.set('sidebar', 280);
    const b = new PanelsStore();
    expect(b.collapsed.pr).toBe(false);
    expect(b.widths.sidebar).toBe(280);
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
});

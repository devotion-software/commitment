import type { RepoTab } from '$lib/types';

/** Derive a display name from a repository path (its basename). */
export function repoNameFromPath(path: string): string {
  const trimmed = path.replace(/[/\\]+$/, '');
  const parts = trimmed.split(/[/\\]/);
  return parts[parts.length - 1] || trimmed || path;
}

let counter = 0;
function nextId(): string {
  counter += 1;
  return `tab-${counter}`;
}

/** Reactive workspace tab store — one tab per open repository (Gitfox-style). */
export class TabsStore {
  tabs = $state<RepoTab[]>([]);
  activeId = $state<string | null>(null);

  get active(): RepoTab | null {
    return this.tabs.find((t) => t.id === this.activeId) ?? null;
  }

  /** Open a repo path as a tab. If already open, focus the existing tab. */
  open(path: string): RepoTab {
    const existing = this.tabs.find((t) => t.path === path);
    if (existing) {
      this.activeId = existing.id;
      return existing;
    }
    const tab: RepoTab = { id: nextId(), path, name: repoNameFromPath(path) };
    this.tabs.push(tab);
    this.activeId = tab.id;
    return tab;
  }

  close(id: string): void {
    const idx = this.tabs.findIndex((t) => t.id === id);
    if (idx === -1) return;
    this.tabs.splice(idx, 1);
    if (this.activeId === id) {
      // Focus the neighbour: prefer the tab that shifted into this slot,
      // otherwise the previous one.
      const next = this.tabs[idx] ?? this.tabs[idx - 1] ?? null;
      this.activeId = next?.id ?? null;
    }
  }

  select(id: string): void {
    if (this.tabs.some((t) => t.id === id)) this.activeId = id;
  }

  /** Focus the next/previous tab, wrapping around. */
  selectRelative(delta: number): void {
    if (this.tabs.length === 0) return;
    const idx = this.tabs.findIndex((t) => t.id === this.activeId);
    const base = idx === -1 ? 0 : idx;
    const next = (base + delta + this.tabs.length) % this.tabs.length;
    this.activeId = this.tabs[next].id;
  }

  /** Snapshot the workspace for session persistence. */
  snapshot(): { tabs: { path: string; name: string }[]; activePath: string | null } {
    return {
      tabs: this.tabs.map((t) => ({ path: t.path, name: t.name })),
      activePath: this.active?.path ?? null,
    };
  }

  /** Restore tabs from a persisted session. Replaces any current tabs. */
  restore(entries: { path: string; name: string }[], activePath: string | null): void {
    this.tabs = entries.map((e) => ({ id: nextId(), path: e.path, name: e.name }));
    const activeTab = this.tabs.find((t) => t.path === activePath);
    this.activeId = activeTab?.id ?? this.tabs[0]?.id ?? null;
  }

  /** Move a tab from one index to another (drag-to-reorder). */
  reorder(from: number, to: number): void {
    if (from === to) return;
    if (from < 0 || from >= this.tabs.length) return;
    if (to < 0 || to >= this.tabs.length) return;
    const [moved] = this.tabs.splice(from, 1);
    this.tabs.splice(to, 0, moved);
  }
}

let singleton: TabsStore | null = null;

export function useTabs(): TabsStore {
  if (!singleton) singleton = new TabsStore();
  return singleton;
}

/** Test-only: reset the singleton between cases. */
export function __resetTabsStore(): void {
  singleton = null;
  counter = 0;
}

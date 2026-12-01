/**
 * Sidebar section store — remembers which sidebar sections (local branches,
 * remote branches, stashes, worktrees, submodules) the user has collapsed.
 * Persisted to localStorage so the sidebar opens the way it was left.
 */

const STORAGE_KEY = 'commitment_sidebar_sections';

/** Sections that start collapsed until the user opens them. Remote branches
 *  are usually long and rarely needed, so they stay out of the way. */
const DEFAULT_COLLAPSED: Record<string, boolean> = { remote: true };

function load(): Record<string, boolean> {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw) as unknown;
    if (!parsed || typeof parsed !== 'object') return {};
    const out: Record<string, boolean> = {};
    for (const [k, v] of Object.entries(parsed as Record<string, unknown>)) {
      if (typeof v === 'boolean') out[k] = v;
    }
    return out;
  } catch {
    return {};
  }
}

export class SidebarSectionsStore {
  collapsed = $state<Record<string, boolean>>(load());

  isCollapsed(id: string): boolean {
    return this.collapsed[id] ?? DEFAULT_COLLAPSED[id] ?? false;
  }

  toggle(id: string): void {
    this.setCollapsed(id, !this.isCollapsed(id));
  }

  setCollapsed(id: string, value: boolean): void {
    this.collapsed[id] = value;
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(this.collapsed));
    } catch {
      // Storage unavailable — state still applies this session.
    }
  }
}

let singleton: SidebarSectionsStore | null = null;

export function useSidebarSections(): SidebarSectionsStore {
  if (!singleton) singleton = new SidebarSectionsStore();
  return singleton;
}

/** Test-only: reset the singleton between cases. */
export function __resetSidebarSectionsStore(): void {
  singleton = null;
}

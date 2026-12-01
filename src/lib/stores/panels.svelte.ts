/**
 * Panel layout store — persists the user-resized widths and collapsed state of
 * the resizable layout panels (projects rail, right panel, changes column),
 * plus which tab the right panel shows. Widths are pixel values clamped to each panel's min/max and applied as
 * CSS variables high in the layout; collapse animates a panel's width to zero.
 */

/** `sidebar` is the tabbed right panel (branches, pull requests, …). */
export type PanelKey = 'rail' | 'sidebar' | 'changes';

/** The tabs of the right panel. */
export type RightTab = 'branches' | 'prs';

/** The projects rail's three states. `compact` shows initials only. */
export type RailMode = 'expanded' | 'compact' | 'hidden';

export interface PanelConfig {
  min: number;
  max: number;
  default: number;
}

/** Per-panel sizing bounds. Mins keep a panel usable; maxes keep it from
 *  swallowing the workspace. */
export const PANEL_CONFIG: Record<PanelKey, PanelConfig> = {
  rail: { min: 140, max: 360, default: 200 },
  sidebar: { min: 200, max: 520, default: 280 },
  changes: { min: 220, max: 640, default: 320 },
};

const PANEL_KEYS: PanelKey[] = ['rail', 'sidebar', 'changes'];

const STORAGE_KEY = 'commitment_panels';
const TAB_KEY = 'commitment_right_tab';

type Widths = Record<PanelKey, number>;
type Collapsed = Record<PanelKey, boolean>;

interface Persisted {
  widths: Widths;
  collapsed: Collapsed;
  /** The projects rail is hidden entirely (independent of expanded/compact,
   *  which `collapsed.rail` keeps, so showing it again restores that). */
  railHidden: boolean;
}

function defaultWidths(): Widths {
  return {
    rail: PANEL_CONFIG.rail.default,
    sidebar: PANEL_CONFIG.sidebar.default,
    changes: PANEL_CONFIG.changes.default,
  };
}

function defaultCollapsed(): Collapsed {
  return { rail: false, sidebar: false, changes: false };
}

function clamp(key: PanelKey, value: number): number {
  const { min, max } = PANEL_CONFIG[key];
  return Math.min(max, Math.max(min, Math.round(value)));
}

function load(): Persisted {
  const widths = defaultWidths();
  const collapsed = defaultCollapsed();
  let railHidden = false;
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return { widths, collapsed, railHidden };
    const parsed = JSON.parse(raw) as Partial<Persisted> & Partial<Widths>;
    // Current shape: { widths, collapsed }. Legacy shape: a flat width map.
    const w = (parsed.widths ?? parsed) as Partial<Widths>;
    const c = (parsed.collapsed ?? {}) as Partial<Collapsed>;
    for (const key of PANEL_KEYS) {
      if (typeof w[key] === 'number') widths[key] = clamp(key, w[key] as number);
      if (typeof c[key] === 'boolean') collapsed[key] = c[key] as boolean;
    }
    railHidden = parsed.railHidden === true;
  } catch {
    // Corrupt/absent storage → defaults.
  }
  return { widths, collapsed, railHidden };
}

function loadRightTab(): RightTab {
  try {
    return localStorage.getItem(TAB_KEY) === 'prs' ? 'prs' : 'branches';
  } catch {
    return 'branches';
  }
}

export class PanelsStore {
  widths = $state<Widths>(defaultWidths());
  collapsed = $state<Collapsed>(defaultCollapsed());
  /** Which tab the right panel shows. */
  rightTab = $state<RightTab>(loadRightTab());
  /** The projects rail is hidden (see `railMode`). */
  railHidden = $state(false);
  /** True while a resize drag is in progress — panels suppress their width
   *  transition so dragging tracks the pointer instead of lagging behind it. */
  dragging = $state(false);

  constructor() {
    const loaded = load();
    this.widths = loaded.widths;
    this.collapsed = loaded.collapsed;
    this.railHidden = loaded.railHidden;
  }

  /** The rail's state: hidden, else compact (initials) or expanded. */
  get railMode(): RailMode {
    if (this.railHidden) return 'hidden';
    return this.collapsed.rail ? 'compact' : 'expanded';
  }

  setRailMode(mode: RailMode): void {
    this.railHidden = mode === 'hidden';
    if (mode !== 'hidden') this.collapsed.rail = mode === 'compact';
    this.#persist();
  }

  /** One control for all three states: expanded → compact → hidden →
   *  expanded. Used by the status bar's projects button, ⇧⌘E and the menu. */
  cycleRailMode(): void {
    const next: Record<RailMode, RailMode> = {
      expanded: 'compact',
      compact: 'hidden',
      hidden: 'expanded',
    };
    this.setRailMode(next[this.railMode]);
  }

  /** Show or hide the rail; showing restores whichever of expanded/compact
   *  it was in before. */
  toggleRailHidden(): void {
    this.railHidden = !this.railHidden;
    this.#persist();
  }

  set(key: PanelKey, value: number): void {
    this.widths[key] = clamp(key, value);
    this.#persist();
  }

  reset(key: PanelKey): void {
    this.widths[key] = PANEL_CONFIG[key].default;
    this.#persist();
  }

  toggleCollapsed(key: PanelKey): void {
    this.collapsed[key] = !this.collapsed[key];
    this.#persist();
  }

  setCollapsed(key: PanelKey, value: boolean): void {
    this.collapsed[key] = value;
    this.#persist();
  }

  setRightTab(tab: RightTab): void {
    this.rightTab = tab;
    try {
      localStorage.setItem(TAB_KEY, tab);
    } catch {
      // Storage unavailable — the tab still applies this session.
    }
  }

  /**
   * Show the right panel on `tab`, or — when it's already open on that tab —
   * hide it. Used by the header's "Pull requests" button and the panel
   * shortcuts, so one control both opens a tab and puts it away.
   */
  toggleRightTab(tab: RightTab): void {
    if (!this.collapsed.sidebar && this.rightTab === tab) {
      this.setCollapsed('sidebar', true);
    } else {
      this.setRightTab(tab);
      this.setCollapsed('sidebar', false);
    }
  }

  #persist(): void {
    try {
      const payload: Persisted = {
        widths: this.widths,
        collapsed: this.collapsed,
        railHidden: this.railHidden,
      };
      localStorage.setItem(STORAGE_KEY, JSON.stringify(payload));
    } catch {
      // Ignore storage failures (private mode, etc.) — state still applies this session.
    }
  }
}

let singleton: PanelsStore | null = null;

/** Shared app-wide panel-layout store. */
export function usePanels(): PanelsStore {
  if (!singleton) singleton = new PanelsStore();
  return singleton;
}

/** Test-only: reset the singleton between cases. */
export function __resetPanelsStore(): void {
  singleton = null;
}

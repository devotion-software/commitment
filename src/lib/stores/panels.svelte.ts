/**
 * Panel layout store — persists the user-resized widths and collapsed state of
 * the resizable layout panels (projects rail, sidebar, changes column, PR
 * panel). Widths are pixel values clamped to each panel's min/max and applied as
 * CSS variables high in the layout; collapse animates a panel's width to zero.
 */

export type PanelKey = 'rail' | 'sidebar' | 'changes' | 'pr';

export interface PanelConfig {
  min: number;
  max: number;
  default: number;
}

/** Per-panel sizing bounds. Mins keep a panel usable; maxes keep it from
 *  swallowing the workspace. */
export const PANEL_CONFIG: Record<PanelKey, PanelConfig> = {
  rail: { min: 140, max: 360, default: 200 },
  sidebar: { min: 160, max: 500, default: 240 },
  changes: { min: 220, max: 640, default: 320 },
  pr: { min: 220, max: 520, default: 300 },
};

const PANEL_KEYS: PanelKey[] = ['rail', 'sidebar', 'changes', 'pr'];

const STORAGE_KEY = 'commitment_panels';

type Widths = Record<PanelKey, number>;
type Collapsed = Record<PanelKey, boolean>;

interface Persisted {
  widths: Widths;
  collapsed: Collapsed;
}

function defaultWidths(): Widths {
  return {
    rail: PANEL_CONFIG.rail.default,
    sidebar: PANEL_CONFIG.sidebar.default,
    changes: PANEL_CONFIG.changes.default,
    pr: PANEL_CONFIG.pr.default,
  };
}

function defaultCollapsed(): Collapsed {
  // The PR panel starts hidden — it's opened from the "Pull requests" button
  // in the view bar when needed, keeping the default layout uncluttered.
  return { rail: false, sidebar: false, changes: false, pr: true };
}

function clamp(key: PanelKey, value: number): number {
  const { min, max } = PANEL_CONFIG[key];
  return Math.min(max, Math.max(min, Math.round(value)));
}

function load(): Persisted {
  const widths = defaultWidths();
  const collapsed = defaultCollapsed();
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return { widths, collapsed };
    const parsed = JSON.parse(raw) as Partial<Persisted> & Partial<Widths>;
    // Current shape: { widths, collapsed }. Legacy shape: a flat width map.
    const w = (parsed.widths ?? parsed) as Partial<Widths>;
    const c = (parsed.collapsed ?? {}) as Partial<Collapsed>;
    for (const key of PANEL_KEYS) {
      if (typeof w[key] === 'number') widths[key] = clamp(key, w[key] as number);
      if (typeof c[key] === 'boolean') collapsed[key] = c[key] as boolean;
    }
  } catch {
    // Corrupt/absent storage → defaults.
  }
  return { widths, collapsed };
}

export class PanelsStore {
  widths = $state<Widths>(defaultWidths());
  collapsed = $state<Collapsed>(defaultCollapsed());
  /** True while a resize drag is in progress — panels suppress their width
   *  transition so dragging tracks the pointer instead of lagging behind it. */
  dragging = $state(false);

  constructor() {
    const loaded = load();
    this.widths = loaded.widths;
    this.collapsed = loaded.collapsed;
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

  #persist(): void {
    try {
      const payload: Persisted = { widths: this.widths, collapsed: this.collapsed };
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

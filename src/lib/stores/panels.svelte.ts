/**
 * Panel layout store — persists the user-resized widths and collapsed state of
 * the resizable columns (the changes file list, the history commit list) and
 * whether the current view's details panel (⌘I) is shown. Widths are pixel
 * values clamped to each panel's min/max and applied as CSS variables high in
 * the layout; collapse animates a panel's width to zero.
 */

/** `changes` is the Changes view's centre column (collapsible, so the diff
 *  can fill the view); `diff` is its right-hand diff panel; `history` is the
 *  History view's right-hand commit details panel. */
export type PanelKey = 'changes' | 'diff' | 'history';

/**
 * The panels you can jump to with a single key. Projects opens the
 * Repositories page; Branches and Pull requests switch to their views; the
 * rest focus a panel of the Changes or History view.
 */
export type FocusPanel = 'projects' | 'branches' | 'files' | 'diff' | 'history' | 'prs';

export const FOCUS_PANELS: { id: FocusPanel; key: string; label: string }[] = [
  { id: 'projects', key: 'p', label: 'Repositories' },
  { id: 'branches', key: 'b', label: 'Branches' },
  { id: 'files', key: 'f', label: 'File changes' },
  { id: 'diff', key: 'd', label: 'Diff' },
  { id: 'history', key: 'h', label: 'History' },
  { id: 'prs', key: 'r', label: 'Pull requests' },
];

export interface PanelConfig {
  min: number;
  max: number;
  default: number;
}

/** Per-panel sizing bounds. Mins keep a panel usable; maxes keep it from
 *  swallowing the workspace. */
export const PANEL_CONFIG: Record<PanelKey, PanelConfig> = {
  changes: { min: 220, max: 640, default: 320 },
  diff: { min: 360, max: 1400, default: 620 },
  history: { min: 360, max: 1200, default: 520 },
};

const PANEL_KEYS: PanelKey[] = ['changes', 'diff', 'history'];

const STORAGE_KEY = 'commitment_panels';
const DETAILS_KEY = 'commitment_details';

type Widths = Record<PanelKey, number>;
type Collapsed = Record<PanelKey, boolean>;

interface Persisted {
  widths: Widths;
  collapsed: Collapsed;
}

function defaultWidths(): Widths {
  return {
    changes: PANEL_CONFIG.changes.default,
    diff: PANEL_CONFIG.diff.default,
    history: PANEL_CONFIG.history.default,
  };
}

function defaultCollapsed(): Collapsed {
  return { changes: false, diff: false, history: false };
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
    // Keys for panels that no longer exist (rail, sidebar) are ignored.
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

function loadDetails(): boolean {
  try {
    return localStorage.getItem(DETAILS_KEY) !== 'hidden';
  } catch {
    return true;
  }
}

export class PanelsStore {
  widths = $state<Widths>(defaultWidths());
  collapsed = $state<Collapsed>(defaultCollapsed());
  /** The current view's right-hand details panel (⌘I): the diff in Changes,
   *  the commit detail in History. */
  details = $state(true);
  /** True while a resize drag is in progress — panels suppress their width
   *  transition so dragging tracks the pointer instead of lagging behind it. */
  dragging = $state(false);

  constructor() {
    const loaded = load();
    this.widths = loaded.widths;
    this.collapsed = loaded.collapsed;
    this.details = loadDetails();
  }

  setDetails(on: boolean): void {
    this.details = on;
    try {
      localStorage.setItem(DETAILS_KEY, on ? 'shown' : 'hidden');
    } catch {
      // Storage unavailable — still applies this session.
    }
  }

  toggleDetails(): void {
    this.setDetails(!this.details);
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

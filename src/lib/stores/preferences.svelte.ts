import { getSetting, setSetting } from '$lib/commands/config';
import type { Accent, CodeFont, Corners, Density, TextSize, UiFont } from '$lib/appearance';

const SETTING_KEY = 'preferences';

/** App-wide user preferences (theme and keybindings have their own stores). */
export interface AppPreferences {
  /** Center panel a repository opens on. */
  defaultView: 'changes' | 'history';
  /** How diffs render by default in a freshly opened repository. */
  defaultDiffView: 'unified' | 'split';
  /** Reopen the previous workspace on startup. */
  restoreSession: boolean;
  /** Show the tab bar and allow multiple repositories open at once. When off,
   *  one repository is open at a time and you switch via the projects list. */
  showTabs: boolean;
  /** Check for a newer signed build automatically at startup. */
  autoUpdateCheck: boolean;
  /** Ask for confirmation before discarding a file's changes. */
  confirmBeforeDiscard: boolean;
  /** Split the changes view into separate "Staged" and "Changes" panes. When
   *  off (default), files are shown in one list with checkboxes to stage them
   *  inline, GitHub-Desktop style. */
  separateStagingSections: boolean;
  /** Show the status bar along the bottom of the window. */
  showStatusBar: boolean;
  /** Show the show/hide buttons for the left and right panels at either end
   *  of the status bar (only while the status bar is shown). */
  showPanelToggles: boolean;
  /** Draw the branch graph beside the commits in history. */
  showCommitGraph: boolean;

  // ── Appearance (SPEC §9) — applied as data-* attributes on <html> by
  //    src/lib/appearance.ts; the theme itself lives in the theme store.
  /** Accent colour on the flat themes (Graphite, Espresso, Daylight). */
  accent: Accent;
  /** Hex colour used when `accent` is `custom`. */
  customAccent: string;
  /** Interface font. */
  uiFont: UiFont;
  /** Code font (diffs, SHAs, paths). */
  codeFont: CodeFont;
  /** Ligatures in the code font. */
  ligatures: boolean;
  /** Scales every text size step. */
  textSize: TextSize;
  /** Scales spacing, row heights and control heights. */
  density: Density;
  /** Scales corner radii. */
  corners: Corners;
}

/** The out-of-the-box preference values. */
export const DEFAULT_PREFERENCES: AppPreferences = {
  defaultView: 'changes',
  defaultDiffView: 'unified',
  restoreSession: true,
  showTabs: false,
  autoUpdateCheck: true,
  confirmBeforeDiscard: true,
  separateStagingSections: false,
  showStatusBar: true,
  showPanelToggles: true,
  showCommitGraph: true,
  accent: 'blue',
  customAccent: '#6ea8fe',
  uiFont: 'inter',
  codeFont: 'jetbrains',
  ligatures: true,
  textSize: 'medium',
  density: 'cozy',
  corners: 'soft',
};

/**
 * Reactive application-preferences store. Values are persisted in the backend
 * settings table (a single JSON blob under `preferences`) and mirrored here for
 * synchronous read access across the UI. Mirrors the keybindings store pattern.
 */
export class PreferencesStore {
  current = $state<AppPreferences>({ ...DEFAULT_PREFERENCES });
  loaded = $state(false);

  /** Load persisted preferences, merging over defaults for forward-compat. */
  async load(): Promise<void> {
    try {
      const raw = await getSetting(SETTING_KEY);
      const parsed = raw ? (JSON.parse(raw) as Partial<AppPreferences>) : {};
      this.current = { ...DEFAULT_PREFERENCES, ...parsed };
    } catch {
      this.current = { ...DEFAULT_PREFERENCES };
    }
    this.loaded = true;
  }

  private async persist(): Promise<void> {
    try {
      await setSetting(SETTING_KEY, JSON.stringify(this.current));
    } catch {
      // Best-effort — the in-memory value still applies for this session.
    }
  }

  /** Update a single preference and persist the whole blob. */
  async set<K extends keyof AppPreferences>(key: K, value: AppPreferences[K]): Promise<void> {
    this.current = { ...this.current, [key]: value };
    await this.persist();
  }

  /** True when a preference still holds its default value. */
  isDefault<K extends keyof AppPreferences>(key: K): boolean {
    return this.current[key] === DEFAULT_PREFERENCES[key];
  }

  /** True when every preference is at its default. */
  get allDefault(): boolean {
    return (Object.keys(DEFAULT_PREFERENCES) as (keyof AppPreferences)[]).every((k) =>
      this.isDefault(k),
    );
  }

  /** Reset a single preference to its default. */
  async reset<K extends keyof AppPreferences>(key: K): Promise<void> {
    await this.set(key, DEFAULT_PREFERENCES[key]);
  }

  /** Reset every preference to defaults. */
  async resetAll(): Promise<void> {
    this.current = { ...DEFAULT_PREFERENCES };
    await this.persist();
  }
}

let singleton: PreferencesStore | null = null;

/** Shared app-wide preferences store. */
export function usePreferences(): PreferencesStore {
  if (!singleton) singleton = new PreferencesStore();
  return singleton;
}

/** Test-only: reset the singleton between cases. */
export function __resetPreferencesStore(): void {
  singleton = null;
}

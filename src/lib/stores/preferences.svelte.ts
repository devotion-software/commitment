import { getSetting, setSetting } from '$lib/commands/config';
import type { Accent, CodeFont, Corners, Density, TextSize, UiFont } from '$lib/appearance';

const SETTING_KEY = 'preferences';

/** App-wide user preferences (theme and keybindings have their own stores). */
export interface AppPreferences {
  /** Center panel a repository opens on. */
  defaultView: 'changes' | 'history';
  /** How diffs render by default in a freshly opened repository. */
  defaultDiffView: 'unified' | 'split';
  /** Long diff lines: wrap onto further lines, or run on and scroll sideways. */
  diffLongLines: 'wrap' | 'scroll';
  /** Reopen the previous workspace on startup. */
  restoreSession: boolean;
  /** Check for a newer signed build automatically at startup. */
  autoUpdateCheck: boolean;
  /** Ask for confirmation before discarding a file's changes. */
  confirmBeforeDiscard: boolean;
  /** Fetch the open repository every this many minutes while the window is
   *  in front (0: never). */
  autoFetchMinutes: number;
  /** Draw the branch graph beside the commits in history. */
  showCommitGraph: boolean;
  /** Changes page: one list of files, each with a tickbox for staged,
   *  instead of separate Changed and Staged lists. */
  combineChangeLists: boolean;
  /** The commit box offers a Conventional Commits type and scope. */
  conventionalCommits: boolean;
  /** Show every date and time as DD/MM/YY HH:mm, not "5m ago" / "Mon". */
  absoluteTimes: boolean;
  /** Show people by their first name only ("Joe", not "Joe Herbert"). */
  firstNamesOnly: boolean;
  /** Hide the views sidebar altogether (views stay on ⌘1–5 and the palette). */
  hideSidebar: boolean;
  /** Folder new clones go into (empty: ask each time). */
  cloneLocation: string;
  /** Which URL a repository picked from your accounts is cloned with. */
  cloneProtocol: 'https' | 'ssh';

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
  /** The installed font the interface uses when `uiFont` is 'custom'. */
  uiFontCustom: string;
  /** The installed font code uses when `codeFont` is 'custom'. */
  codeFontCustom: string;
  /** Ligatures in the code font. */
  ligatures: boolean;
  /** Scales every text size step. */
  textSize: TextSize;
  /** Scales spacing, row heights and control heights. */
  density: Density;
  /** Scales corner radii. */
  corners: Corners;
  /** Turn off animations, whatever the system setting (SPEC §10). */
  reduceMotion: boolean;

  // ── Keyboard
  /** Show each button's keyboard shortcut on it. */
  buttonKeys: boolean;
  /** Keyboard only: hide buttons whose action has a shortcut. */
  keyboardOnly: boolean;
}

/** The out-of-the-box preference values. */
export const DEFAULT_PREFERENCES: AppPreferences = {
  defaultView: 'changes',
  defaultDiffView: 'unified',
  diffLongLines: 'wrap',
  restoreSession: true,
  autoUpdateCheck: true,
  confirmBeforeDiscard: true,
  autoFetchMinutes: 10,
  showCommitGraph: true,
  combineChangeLists: false,
  conventionalCommits: false,
  absoluteTimes: false,
  firstNamesOnly: false,
  hideSidebar: false,
  cloneLocation: '',
  cloneProtocol: 'https',
  accent: 'blue',
  customAccent: '#6ea8fe',
  uiFont: 'inter',
  codeFont: 'jetbrains',
  uiFontCustom: '',
  codeFontCustom: '',
  ligatures: true,
  textSize: 'medium',
  density: 'cozy',
  corners: 'soft',
  reduceMotion: false,
  buttonKeys: true,
  keyboardOnly: false,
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

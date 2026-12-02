/**
 * Appearance preferences → attributes on <html> (SPEC §9).
 *
 * The CSS for each attribute lives in src/styles/themes/appearance.css. The
 * applied attributes are also mirrored to localStorage so the inline script in
 * src/app.html can restore them before the app mounts (preferences load
 * asynchronously from the backend), avoiding a flash of the wrong look.
 */

export const ACCENTS = ['blue', 'violet', 'green', 'orange', 'pink', 'teal', 'custom'] as const;
export const UI_FONTS = ['inter', 'plex', 'grotesk', 'system'] as const;
export const CODE_FONTS = ['jetbrains', 'plexmono', 'fira', 'system'] as const;
export const TEXT_SIZES = ['small', 'medium', 'large'] as const;
export const DENSITIES = ['compact', 'cozy', 'roomy'] as const;
export const CORNERS = ['sharp', 'soft', 'round'] as const;

export type Accent = (typeof ACCENTS)[number];
export type UiFont = (typeof UI_FONTS)[number];
export type CodeFont = (typeof CODE_FONTS)[number];
export type TextSize = (typeof TEXT_SIZES)[number];
export type Density = (typeof DENSITIES)[number];
export type Corners = (typeof CORNERS)[number];

/** The subset of preferences that drive appearance. */
export interface AppearancePrefs {
  accent: Accent;
  customAccent: string;
  uiFont: UiFont;
  codeFont: CodeFont;
  ligatures: boolean;
  textSize: TextSize;
  density: Density;
  corners: Corners;
  reduceMotion?: boolean;
  /** Show each button's keycap (off: the buttons stay, their keys don't). */
  buttonKeys?: boolean;
  /** Keyboard only: hide the buttons that have a key; their keys still work. */
  keyboardOnly?: boolean;
}

export const APPEARANCE_STORAGE_KEY = 'commitment_appearance';

/** Inline variables a custom accent sets (and that we clear otherwise). */
const ACCENT_VARS = ['--accent-dark', '--accent-light'] as const;

const HEX_COLOUR = /^#(?:[0-9a-f]{3}|[0-9a-f]{6})$/i;

export function isHexColour(value: string): boolean {
  return HEX_COLOUR.test(value.trim());
}

export interface AppearanceState {
  attrs: Record<string, string>;
  vars: Record<string, string>;
}

/** Compute the root attributes and inline variables for a set of preferences.
 *  An invalid custom accent falls back to blue. */
export function appearanceState(p: AppearancePrefs): AppearanceState {
  const custom = p.accent === 'custom' && isHexColour(p.customAccent);
  const accent = p.accent === 'custom' && !custom ? 'blue' : p.accent;
  const hex = p.customAccent.trim();
  return {
    attrs: {
      'data-accent': accent,
      'data-ui-font': p.uiFont,
      'data-code-font': p.codeFont,
      'data-ligatures': p.ligatures ? 'on' : 'off',
      'data-text-size': p.textSize,
      'data-density': p.density,
      'data-corners': p.corners,
      'data-motion': p.reduceMotion ? 'reduced' : 'full',
      'data-button-keys': p.buttonKeys === false ? 'off' : 'on',
      'data-buttons': p.keyboardOnly ? 'keyboard-only' : 'shown',
    },
    vars: custom ? { '--accent-dark': hex, '--accent-light': hex } : {},
  };
}

/** Apply appearance preferences to the document root and mirror them for the
 *  pre-mount script. */
export function applyAppearance(p: AppearancePrefs): void {
  if (typeof document === 'undefined') return;
  const root = document.documentElement;
  const state = appearanceState(p);
  for (const [k, v] of Object.entries(state.attrs)) root.setAttribute(k, v);
  for (const k of ACCENT_VARS) {
    if (state.vars[k]) root.style.setProperty(k, state.vars[k]);
    else root.style.removeProperty(k);
  }
  try {
    localStorage.setItem(APPEARANCE_STORAGE_KEY, JSON.stringify(state));
  } catch {
    // Storage unavailable — the attributes still apply for this session.
  }
}

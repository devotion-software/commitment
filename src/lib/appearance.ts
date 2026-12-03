/**
 * Appearance preferences → attributes on <html> (SPEC §9).
 *
 * The CSS for each attribute lives in src/styles/themes/appearance.css. The
 * applied attributes are also mirrored to localStorage so the inline script in
 * src/app.html can restore them before the app mounts (preferences load
 * asynchronously from the backend), avoiding a flash of the wrong look.
 */

export const ACCENTS = ['blue', 'violet', 'green', 'orange', 'pink', 'teal', 'custom'] as const;
/** 'custom': any installed font, named by uiFontCustom / codeFontCustom. */
export const UI_FONTS = ['inter', 'plex', 'grotesk', 'system', 'custom'] as const;
export const CODE_FONTS = ['jetbrains', 'plexmono', 'fira', 'system', 'custom'] as const;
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
  /** The installed font family `uiFont: 'custom'` uses. */
  uiFontCustom?: string;
  /** The installed font family `codeFont: 'custom'` uses. */
  codeFontCustom?: string;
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

/** Inline variables a custom accent / font sets (and that we clear otherwise). */
const INLINE_VARS = [
  '--accent-dark',
  '--accent-light',
  '--font-family-ui',
  '--font-family-mono',
] as const;

/** A font family name as a CSS string, with fallbacks after it. */
function family(name: string, fallback: string): string {
  return `"${name.replace(/["\\\n]/g, '')}", ${fallback}`;
}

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
  // An installed font by name; with none named, the default font.
  const uiName = p.uiFont === 'custom' ? (p.uiFontCustom ?? '').trim() : '';
  const codeName = p.codeFont === 'custom' ? (p.codeFontCustom ?? '').trim() : '';
  const vars: Record<string, string> = {};
  if (custom) vars['--accent-dark'] = vars['--accent-light'] = hex;
  if (uiName) vars['--font-family-ui'] = family(uiName, 'system-ui, sans-serif');
  if (codeName) vars['--font-family-mono'] = family(codeName, 'ui-monospace, monospace');
  return {
    attrs: {
      'data-accent': accent,
      'data-ui-font': p.uiFont === 'custom' && !uiName ? 'inter' : p.uiFont,
      'data-code-font': p.codeFont === 'custom' && !codeName ? 'jetbrains' : p.codeFont,
      'data-ligatures': p.ligatures ? 'on' : 'off',
      'data-text-size': p.textSize,
      'data-density': p.density,
      'data-corners': p.corners,
      'data-motion': p.reduceMotion ? 'reduced' : 'full',
      'data-button-keys': p.buttonKeys === false ? 'off' : 'on',
      'data-buttons': p.keyboardOnly ? 'keyboard-only' : 'shown',
    },
    vars,
  };
}

/** Apply appearance preferences to the document root and mirror them for the
 *  pre-mount script. */
export function applyAppearance(p: AppearancePrefs): void {
  if (typeof document === 'undefined') return;
  const root = document.documentElement;
  const state = appearanceState(p);
  for (const [k, v] of Object.entries(state.attrs)) root.setAttribute(k, v);
  for (const k of INLINE_VARS) {
    if (state.vars[k]) root.style.setProperty(k, state.vars[k]);
    else root.style.removeProperty(k);
  }
  try {
    localStorage.setItem(APPEARANCE_STORAGE_KEY, JSON.stringify(state));
  } catch {
    // Storage unavailable — the attributes still apply for this session.
  }
}

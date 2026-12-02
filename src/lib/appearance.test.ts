import { describe, it, expect, beforeEach } from 'vitest';
import {
  applyAppearance,
  appearanceState,
  isHexColour,
  APPEARANCE_STORAGE_KEY,
  type AppearancePrefs,
} from './appearance';
import { DEFAULT_PREFERENCES } from '$lib/stores/preferences.svelte';

const base: AppearancePrefs = { ...DEFAULT_PREFERENCES };

describe('appearance', () => {
  beforeEach(() => {
    localStorage.clear();
    const root = document.documentElement;
    for (const a of Array.from(root.attributes)) {
      if (a.name.startsWith('data-')) root.removeAttribute(a.name);
    }
    root.removeAttribute('style');
  });

  it('maps the defaults to root attributes', () => {
    expect(appearanceState(base)).toEqual({
      attrs: {
        'data-accent': 'blue',
        'data-ui-font': 'inter',
        'data-code-font': 'jetbrains',
        'data-ligatures': 'on',
        'data-text-size': 'medium',
        'data-density': 'cozy',
        'data-corners': 'soft',
        'data-motion': 'full',
        'data-button-keys': 'on',
        'data-buttons': 'shown',
      },
      vars: {},
    });
  });

  it('the keyboard settings hide button keycaps or the keyed buttons themselves', () => {
    const attrs = appearanceState({ ...base, buttonKeys: false, keyboardOnly: true }).attrs;
    expect(attrs['data-button-keys']).toBe('off');
    expect(attrs['data-buttons']).toBe('keyboard-only');
  });

  it('Reduce motion sets data-motion so every duration drops to zero', () => {
    applyAppearance({ ...base, reduceMotion: true });
    expect(document.documentElement.getAttribute('data-motion')).toBe('reduced');
    applyAppearance(base);
    expect(document.documentElement.getAttribute('data-motion')).toBe('full');
  });

  it('applies attributes and mirrors them to localStorage', () => {
    applyAppearance({ ...base, density: 'compact', ligatures: false, accent: 'teal' });
    const root = document.documentElement;
    expect(root.getAttribute('data-density')).toBe('compact');
    expect(root.getAttribute('data-ligatures')).toBe('off');
    expect(root.getAttribute('data-accent')).toBe('teal');
    const mirrored = JSON.parse(localStorage.getItem(APPEARANCE_STORAGE_KEY)!);
    expect(mirrored.attrs['data-density']).toBe('compact');
  });

  it('a custom accent sets the accent variables inline, and clears them after', () => {
    const root = document.documentElement;
    applyAppearance({ ...base, accent: 'custom', customAccent: '#ff8800' });
    expect(root.getAttribute('data-accent')).toBe('custom');
    expect(root.style.getPropertyValue('--accent-dark')).toBe('#ff8800');
    expect(root.style.getPropertyValue('--accent-light')).toBe('#ff8800');
    applyAppearance({ ...base, accent: 'pink' });
    expect(root.style.getPropertyValue('--accent-dark')).toBe('');
  });

  it('an invalid custom accent falls back to blue', () => {
    const state = appearanceState({ ...base, accent: 'custom', customAccent: 'nope' });
    expect(state.attrs['data-accent']).toBe('blue');
    expect(state.vars).toEqual({});
  });

  it('recognises hex colours', () => {
    expect(isHexColour('#abc')).toBe(true);
    expect(isHexColour('#A1B2C3')).toBe(true);
    expect(isHexColour('abc')).toBe(false);
    expect(isHexColour('#abcd')).toBe(false);
  });
});

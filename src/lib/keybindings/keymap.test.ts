import { describe, it, expect } from 'vitest';
import { COMMANDS } from './defaults';
import {
  chordFromEvent,
  displayChord,
  effectiveBindings,
  chordIndex,
  findConflict,
  type CommandDef,
  chordKeys,
} from './keymap';

function ev(
  key: string,
  mods: Partial<{ meta: boolean; ctrl: boolean; alt: boolean; shift: boolean }> = {},
) {
  return {
    key,
    metaKey: mods.meta ?? false,
    ctrlKey: mods.ctrl ?? false,
    altKey: mods.alt ?? false,
    shiftKey: mods.shift ?? false,
  };
}

describe('chordFromEvent', () => {
  it('normalises a simple mod chord', () => {
    expect(chordFromEvent(ev('k', { meta: true }))).toBe('Mod+k');
    expect(chordFromEvent(ev('K', { ctrl: true }))).toBe('Mod+k');
  });

  it('orders modifiers Mod, Alt, Shift', () => {
    expect(chordFromEvent(ev('ArrowRight', { meta: true, alt: true }))).toBe('Mod+Alt+ArrowRight');
    expect(chordFromEvent(ev('p', { ctrl: true, shift: true }))).toBe('Mod+Shift+p');
  });

  it('reads the physical key under ⌥, which types another character on macOS', () => {
    const e = { ...ev('ß', { meta: true, alt: true }), code: 'KeyS' };
    expect(chordFromEvent(e)).toBe('Mod+Alt+s');
    expect(chordFromEvent({ ...ev('€', { alt: true }), code: 'Digit2' })).toBe('Alt+2');
    // Without ⌥ the typed character still wins (other layouts).
    expect(chordFromEvent({ ...ev('z', { meta: true }), code: 'KeyY' })).toBe('Mod+z');
  });

  it('keeps named keys verbatim', () => {
    expect(chordFromEvent(ev('Enter', { meta: true }))).toBe('Mod+Enter');
    expect(chordFromEvent(ev('Escape'))).toBe('Escape');
  });

  it('returns null for a bare modifier press', () => {
    expect(chordFromEvent(ev('Meta', { meta: true }))).toBeNull();
    expect(chordFromEvent(ev('Shift', { shift: true }))).toBeNull();
  });
});

describe('displayChord', () => {
  it('renders mac glyphs', () => {
    expect(displayChord('Mod+k', true)).toBe('⌘K');
    expect(displayChord('Mod+Shift+a', true)).toBe('⌘⇧A');
    expect(displayChord('Mod+Alt+ArrowRight', true)).toBe('⌘⌥→');
  });

  it('renders non-mac text', () => {
    expect(displayChord('Mod+k', false)).toBe('Ctrl+K');
  });

  it('is empty for a null chord', () => {
    expect(displayChord(null)).toBe('');
  });
});

const cmds: CommandDef[] = [
  { id: 'a', label: 'A', category: 'X', defaultChord: 'Mod+a' },
  { id: 'b', label: 'B', category: 'X', defaultChord: 'Mod+b' },
  { id: 'c', label: 'C', category: 'X', defaultChord: null },
];

describe('effectiveBindings', () => {
  it('uses defaults with no overrides', () => {
    const m = effectiveBindings(cmds, {});
    expect(m.get('a')).toBe('Mod+a');
    expect(m.get('c')).toBeNull();
  });

  it('applies overrides and unbinds on empty', () => {
    const m = effectiveBindings(cmds, { a: 'Mod+x', b: '' });
    expect(m.get('a')).toBe('Mod+x');
    expect(m.get('b')).toBeNull();
  });
});

describe('chordIndex + findConflict', () => {
  it('builds a reverse index skipping unbound', () => {
    const idx = chordIndex(effectiveBindings(cmds, {}));
    expect(idx.get('Mod+a')).toBe('a');
    expect(idx.has('')).toBe(false);
  });

  it('detects a conflict with another command', () => {
    const m = effectiveBindings(cmds, {});
    // Trying to bind 'b' to 'Mod+a' conflicts with 'a'.
    expect(findConflict(m, 'Mod+a', 'b')).toBe('a');
  });

  it('does not conflict with itself', () => {
    const m = effectiveBindings(cmds, {});
    expect(findConflict(m, 'Mod+a', 'a')).toBeNull();
  });

  it('no conflict for a free chord', () => {
    const m = effectiveBindings(cmds, {});
    expect(findConflict(m, 'Mod+z', 'b')).toBeNull();
  });
});

describe('chordKeys', () => {
  it('splits a chord into one display key per keycap', () => {
    expect(chordKeys('Mod+Shift+p')).toEqual(['⌘', '⇧', 'P']);
    expect(chordKeys('Mod+Alt+ArrowRight')).toEqual(['⌘', '⌥', '→']);
    expect(chordKeys('Mod+Shift+p', false)).toEqual(['Ctrl', 'Shift', 'P']);
    expect(chordKeys(null)).toEqual([]);
  });
});

describe('default keymap', () => {
  it('has no two commands on the same chord', () => {
    const chords = COMMANDS.map((c) => c.defaultChord).filter(Boolean);
    expect(new Set(chords).size).toBe(chords.length);
  });

  it('opens Repos and each view with a single letter', () => {
    const chord = (id: string) => COMMANDS.find((c) => c.id === id)?.defaultChord;
    expect(
      [
        'show-repositories',
        'show-changes',
        'show-history',
        'show-branches',
        'show-stashes',
        'show-prs',
      ].map(chord),
    ).toEqual(['r', 'c', 'h', 'b', 's', 'p']);
  });

  it('clones with ⌘⌥O and fetches every repo with ⌘⌥⇧↓', () => {
    const chord = (id: string) => COMMANDS.find((c) => c.id === id)?.defaultChord;
    expect(chord('clone-repo')).toBe('Mod+Alt+o');
    expect(chord('fetch-all-repos')).toBe('Mod+Alt+Shift+ArrowDown');
  });

  it('starts a new pull request with n', () => {
    expect(COMMANDS.find((c) => c.id === 'new-pull-request')?.defaultChord).toBe('n');
  });

  it('undoes the last commit with ⌘⌥Z, leaving ⌘Z alone', () => {
    expect(COMMANDS.find((c) => c.id === 'undo-last-commit')?.defaultChord).toBe('Mod+Alt+z');
    expect(COMMANDS.some((c) => c.defaultChord === 'Mod+z')).toBe(false);
  });
});

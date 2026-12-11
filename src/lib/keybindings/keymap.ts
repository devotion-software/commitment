//! Pure keybinding logic: chord normalisation, keymap resolution and conflict
//! detection. Deliberately framework-free so it is fully unit-testable.

/** A command that can be bound to a key chord. */
export interface CommandDef {
  id: string;
  label: string;
  category: string;
  /** Default chord, or null for an unbound command. */
  defaultChord: string | null;
  /** A key of one view's list or diff, read by that view while it has focus
   *  (Unstage the file, Rename…): never run from elsewhere or the palette. */
  scoped?: boolean;
}

/** Modifier keys that never form a chord on their own. */
const MODIFIER_KEYS = new Set(['Control', 'Meta', 'Shift', 'Alt', 'AltGraph', 'OS']);

/**
 * The key part of a chord. With ⌥ held, macOS types a different character
 * (⌥S is `ß`, ⌥2 is `€`), so a letter or digit is read from the physical key
 * instead: ⌘⌥S is `Mod+Alt+s`, as written in the keymap.
 */
function keyOf(e: { key: string; altKey: boolean; code?: string }): string {
  if (e.altKey && e.code) {
    const m = /^(?:Key([A-Z])|Digit([0-9]))$/.exec(e.code);
    if (m) return (m[1] ?? m[2]).toLowerCase();
  }
  return e.key.length === 1 ? e.key.toLowerCase() : e.key;
}

/**
 * Normalise a keyboard event into a canonical chord string, e.g. `Mod+K`,
 * `Mod+Alt+ArrowRight`, `Mod+Shift+P`. `Mod` is Cmd on macOS / Ctrl elsewhere
 * (we treat metaKey and ctrlKey identically). Returns null for a bare modifier
 * press.
 */
export function chordFromEvent(e: {
  key: string;
  metaKey: boolean;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  code?: string;
}): string | null {
  if (MODIFIER_KEYS.has(e.key)) return null;
  const parts: string[] = [];
  if (e.metaKey || e.ctrlKey) parts.push('Mod');
  if (e.altKey) parts.push('Alt');
  if (e.shiftKey) parts.push('Shift');
  parts.push(keyOf(e));
  return parts.join('+');
}

/**
 * Split a chord into display-formatted keys, one per keycap: on macOS the
 * modifier glyphs (⌘ ⌥ ⇧), elsewhere their names. `Mod+Shift+p` → `['⌘','⇧','P']`.
 */
export function chordKeys(chord: string | null, mac = true): string[] {
  if (!chord) return [];
  return chord.split('+').map((part) => {
    if (part === 'Mod') return mac ? '⌘' : 'Ctrl';
    if (part === 'Alt') return mac ? '⌥' : 'Alt';
    if (part === 'Shift') return mac ? '⇧' : 'Shift';
    if (part === 'ArrowRight') return '→';
    if (part === 'ArrowLeft') return '←';
    if (part === 'ArrowUp') return '↑';
    if (part === 'ArrowDown') return '↓';
    if (part === 'Enter') return '↵';
    if (part === 'Escape') return 'Esc';
    if (part === 'Backspace') return '⌫';
    if (part === 'Tab') return mac ? '⇥' : 'Tab';
    if (part.length === 1) return part.toUpperCase();
    return part;
  });
}

/** A chord as one display string (`⌘⇧P` on macOS, `Ctrl+Shift+P` elsewhere). */
export function displayChord(chord: string | null, mac = true): string {
  return chordKeys(chord, mac).join(mac ? '' : '+');
}

/**
 * Resolve the effective bindings: start from each command's default, then apply
 * user overrides (a map of commandId → chord, where an empty chord unbinds).
 */
export function effectiveBindings(
  commands: CommandDef[],
  overrides: Record<string, string>,
): Map<string, string | null> {
  const map = new Map<string, string | null>();
  for (const cmd of commands) {
    if (Object.prototype.hasOwnProperty.call(overrides, cmd.id)) {
      const chord = overrides[cmd.id];
      map.set(cmd.id, chord === '' ? null : chord);
    } else {
      map.set(cmd.id, cmd.defaultChord);
    }
  }
  return map;
}

/** Build a reverse chord → commandId lookup from effective bindings. */
export function chordIndex(bindings: Map<string, string | null>): Map<string, string> {
  const index = new Map<string, string>();
  for (const [id, chord] of bindings) {
    if (chord) index.set(chord, id);
  }
  return index;
}

/**
 * Find the command currently bound to `chord`, excluding `exceptId` (the
 * command being edited). Returns the conflicting commandId, or null.
 */
export function findConflict(
  bindings: Map<string, string | null>,
  chord: string,
  exceptId: string,
): string | null {
  for (const [id, c] of bindings) {
    if (id !== exceptId && c === chord) return id;
  }
  return null;
}

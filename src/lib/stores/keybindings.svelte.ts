import { COMMANDS } from '$lib/keybindings/defaults';
import {
  chordFromEvent,
  chordIndex,
  effectiveBindings,
  findConflict,
  type CommandDef,
} from '$lib/keybindings/keymap';
import { getSetting, setSetting } from '$lib/commands/config';

const SETTING_KEY = 'keybindings';

/** Reactive keybinding store: default keymap + user overrides, resolution and
 *  conflict detection. Overrides persist in the app settings. */
export class KeybindingsStore {
  readonly commands: CommandDef[] = COMMANDS;
  /** commandId → chord ('' means explicitly unbound). */
  overrides = $state<Record<string, string>>({});
  loaded = $state(false);

  /** Effective commandId → chord|null. Worked out again only when the
   *  overrides change, not on every key press or chord lookup. */
  readonly bindings: Map<string, string | null> = $derived(
    effectiveBindings(this.commands, this.overrides),
  );
  /** chord → commandId, for resolving key presses anywhere: not the keys a
   *  view reads itself (scoped). */
  readonly #byChord: Map<string, string> = $derived(
    chordIndex(
      new Map([...this.bindings].filter(([id]) => !this.commands.find((c) => c.id === id)?.scoped)),
    ),
  );

  /** Chord for a command, or null. */
  chordFor(id: string): string | null {
    return this.bindings.get(id) ?? null;
  }

  /** Resolve a keyboard event to a command id, or null. */
  resolve(e: KeyboardEvent): string | null {
    const chord = chordFromEvent(e);
    if (!chord) return null;
    return this.#byChord.get(chord) ?? null;
  }

  /** Whether `e` is the key bound to `id` (for a view's own, scoped keys). */
  is(e: KeyboardEvent, id: string): boolean {
    const chord = this.chordFor(id);
    return !!chord && chordFromEvent(e) === chord;
  }

  /** The command that would conflict if `id` were bound to `chord`. */
  conflictFor(chord: string, id: string): string | null {
    return findConflict(this.bindings, chord, id);
  }

  async load(): Promise<void> {
    try {
      const raw = await getSetting(SETTING_KEY);
      this.overrides = renamed(raw ? (JSON.parse(raw) as Record<string, string>) : {});
    } catch {
      this.overrides = {};
    }
    this.loaded = true;
  }

  private async persist(): Promise<void> {
    try {
      await setSetting(SETTING_KEY, JSON.stringify(this.overrides));
    } catch {
      // Persistence is best-effort; the in-memory keymap still applies.
    }
  }

  /** Rebind a command to `chord` (or '' to unbind). */
  async rebind(id: string, chord: string): Promise<void> {
    this.overrides = { ...this.overrides, [id]: chord };
    await this.persist();
  }

  /** Reset a command to its default binding. */
  async reset(id: string): Promise<void> {
    const next = { ...this.overrides };
    delete next[id];
    this.overrides = next;
    await this.persist();
  }

  /** Reset every binding to defaults. */
  async resetAll(): Promise<void> {
    this.overrides = {};
    await this.persist();
  }
}

/** Commands whose id changed: a remap saved under the old id carries over. */
const RENAMED: Record<string, string> = { 'toggle-projects': 'show-repositories' };

function renamed(overrides: Record<string, string>): Record<string, string> {
  const out: Record<string, string> = {};
  for (const [id, chord] of Object.entries(overrides)) out[RENAMED[id] ?? id] = chord;
  return out;
}

let singleton: KeybindingsStore | null = null;

export function useKeybindings(): KeybindingsStore {
  if (!singleton) singleton = new KeybindingsStore();
  return singleton;
}

export function __resetKeybindingsStore(): void {
  singleton = null;
}

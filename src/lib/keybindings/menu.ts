//! The native menu's items, worded and keyed from the keymap: one label per
//! command (the menu, the palette and Settings say the same), and the key you
//! bound, not a fixed one.

import type { CommandDef } from './keymap';

/** A native menu item and the command it runs. `native`: its menu takes its
 *  keys itself (the app menu, beside ⌘Q and ⌘H), so only a chord with ⌘, ⌃
 *  or ⌥ is shown there — a plain letter would stop that letter being typed.
 *  Every other menu only shows its keys, and the page acts on them. */
export interface MenuBinding {
  menuId: string;
  command: string;
  native?: boolean;
}

export const MENU_BINDINGS: MenuBinding[] = [
  { menuId: 'settings', command: 'open-settings', native: true },
  { menuId: 'manage-accounts', command: 'manage-accounts', native: true },
  // File
  { menuId: 'new-window', command: 'new-window' },
  { menuId: 'open-repo', command: 'open-repo' },
  { menuId: 'init-repo', command: 'init-repo' },
  { menuId: 'clone-repo', command: 'clone-repo' },
  // Repository
  { menuId: 'add-remote', command: 'add-remote' },
  { menuId: 'fetch', command: 'fetch' },
  { menuId: 'pull', command: 'pull' },
  { menuId: 'push', command: 'push' },
  { menuId: 'force-push', command: 'force-push' },
  { menuId: 'commit', command: 'commit' },
  { menuId: 'commit-all', command: 'commit-all' },
  { menuId: 'stage-all', command: 'stage-all' },
  { menuId: 'unstage-all', command: 'unstage-all' },
  { menuId: 'stash', command: 'stash' },
  { menuId: 'stash-pop', command: 'stash-pop' },
  { menuId: 'refresh', command: 'refresh' },
  { menuId: 'bisect', command: 'bisect' },
  { menuId: 'repo-settings', command: 'repo-settings' },
  // View
  { menuId: 'show-changes', command: 'show-changes' },
  { menuId: 'show-history', command: 'show-history' },
  { menuId: 'show-branches', command: 'show-branches' },
  { menuId: 'show-stashes', command: 'show-stashes' },
  { menuId: 'show-prs', command: 'show-prs' },
  { menuId: 'show-checks', command: 'show-checks' },
  { menuId: 'command-palette', command: 'command-palette' },
  { menuId: 'show-repositories', command: 'show-repositories' },
  { menuId: 'toggle-sidebar', command: 'toggle-sidebar' },
  { menuId: 'toggle-details', command: 'toggle-details' },
  { menuId: 'toggle-file-list', command: 'toggle-file-list' },
  { menuId: 'toggle-diff-layout', command: 'toggle-diff-layout' },
  { menuId: 'cycle-theme', command: 'cycle-theme' },
];

/** "Undo Last Commit (if not pushed)" → "Undo Last Commit": the label's
 *  title, as the menu and the palette show it. */
export function commandTitle(label: string): string {
  return label.replace(/\s*\(.*\)$/, '');
}

/** A keymap chord as a native menu accelerator: `Mod+Shift+s` →
 *  `CmdOrCtrl+Shift+S`. Key names (ArrowUp, Enter, [, /) are the menu's too. */
export function menuAccelerator(chord: string | null): string | null {
  if (!chord) return null;
  return chord
    .split('+')
    .map((part, i, all) => {
      if (i < all.length - 1) return part === 'Mod' ? 'CmdOrCtrl' : part;
      return part.length === 1 ? part.toUpperCase() : part;
    })
    .join('+');
}

/** Whether a chord holds ⌘ / ⌃ or ⌥ (so it can't be typed as text). */
const hasModifier = (chord: string) => /(^|\+)(Mod|Alt)\+/.test(chord);

export interface MenuItemUpdate {
  id: string;
  text: string;
  accelerator: string | null;
}

/** Each menu item's text and key, from the commands and the current keymap. */
export function menuUpdates(
  commands: CommandDef[],
  chordFor: (id: string) => string | null,
): MenuItemUpdate[] {
  const byId = new Map(commands.map((c) => [c.id, c]));
  return MENU_BINDINGS.flatMap(({ menuId, command, native }) => {
    const def = byId.get(command);
    if (!def) return [];
    const chord = chordFor(command);
    const shown = chord && (!native || hasModifier(chord)) ? chord : null;
    return [{ id: menuId, text: commandTitle(def.label), accelerator: menuAccelerator(shown) }];
  });
}

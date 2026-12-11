import { describe, it, expect } from 'vitest';
import { COMMANDS } from './defaults';
import { effectiveBindings } from './keymap';
import { MENU_BINDINGS, commandTitle, menuAccelerator, menuUpdates } from './menu';

describe('native menu', () => {
  it('turns chords into menu accelerators', () => {
    expect(menuAccelerator('Mod+Shift+s')).toBe('CmdOrCtrl+Shift+S');
    expect(menuAccelerator('c')).toBe('C');
    expect(menuAccelerator('Mod+Alt+ArrowDown')).toBe('CmdOrCtrl+Alt+ArrowDown');
    expect(menuAccelerator('Mod+Enter')).toBe('CmdOrCtrl+Enter');
    expect(menuAccelerator(null)).toBeNull();
  });

  it('has a command for every menu item', () => {
    const ids = new Set(COMMANDS.map((c) => c.id));
    for (const b of MENU_BINDINGS) expect(ids, b.command).toContain(b.command);
  });

  it('words items as the keymap does, and keys them as bound', () => {
    const bindings = effectiveBindings(COMMANDS, { 'stage-all': 'Mod+Alt+a', fetch: '' });
    const updates = menuUpdates(COMMANDS, (id) => bindings.get(id) ?? null);
    const of = (id: string) => updates.find((u) => u.id === id)!;
    expect(of('stage-all').accelerator).toBe('CmdOrCtrl+Alt+A');
    expect(of('fetch').accelerator).toBeNull();
    expect(of('fetch').text).toBe('Fetch');
    expect(of('stash').text).toBe(commandTitle(COMMANDS.find((c) => c.id === 'stash')!.label));
    expect(of('stash-pop').text).toBe('Restore and Delete Latest Stash');
    expect(of('show-changes').accelerator).toBe('C');
  });

  it('shows no plain key in the app menu, which takes its keys itself', () => {
    const bindings = effectiveBindings(COMMANDS, { 'open-settings': 'g' });
    const updates = menuUpdates(COMMANDS, (id) => bindings.get(id) ?? null);
    expect(updates.find((u) => u.id === 'settings')!.accelerator).toBeNull();
  });
});

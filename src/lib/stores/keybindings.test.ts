import { describe, it, expect, beforeEach, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import { KeybindingsStore, useKeybindings, __resetKeybindingsStore } from './keybindings.svelte';

const mockInvoke = vi.mocked(invoke);

function key(k: string, mods: Partial<KeyboardEventInit> = {}): KeyboardEvent {
  return new KeyboardEvent('keydown', { key: k, ...mods });
}

/** The JSON last written to the `keybindings` setting. */
function lastSaved(): Record<string, string> {
  const calls = mockInvoke.mock.calls.filter(([cmd]) => cmd === 'set_setting');
  const args = calls.at(-1)?.[1] as { key: string; value: string };
  expect(args.key).toBe('keybindings');
  return JSON.parse(args.value);
}

describe('KeybindingsStore', () => {
  beforeEach(() => {
    __resetKeybindingsStore();
    mockInvoke.mockReset();
    mockInvoke.mockResolvedValue(undefined);
  });

  it('uses the default chords before anything is loaded', () => {
    const store = new KeybindingsStore();
    expect(store.loaded).toBe(false);
    expect(store.chordFor('command-palette')).toBe('Mod+k');
    expect(store.chordFor('no-such-command')).toBeNull();
  });

  it('resolves key events to commands, treating Ctrl like Cmd', () => {
    const store = new KeybindingsStore();
    expect(store.resolve(key('k', { metaKey: true }))).toBe('command-palette');
    expect(store.resolve(key('K', { ctrlKey: true }))).toBe('command-palette');
    expect(store.resolve(key('r', { metaKey: true }))).toBe('refresh');
    // Nothing bound, or a bare modifier.
    expect(store.resolve(key('F13'))).toBeNull();
    expect(store.resolve(key('Meta', { metaKey: true }))).toBeNull();
  });

  it('loads saved overrides, which win over the defaults ("" unbinds)', async () => {
    mockInvoke.mockImplementation(async (cmd: string) =>
      cmd === 'get_setting' ? JSON.stringify({ 'command-palette': 'Mod+p', refresh: '' }) : null,
    );
    const store = new KeybindingsStore();
    await store.load();
    expect(mockInvoke).toHaveBeenCalledWith('get_setting', { key: 'keybindings' });
    expect(store.loaded).toBe(true);
    expect(store.chordFor('command-palette')).toBe('Mod+p');
    expect(store.chordFor('refresh')).toBeNull();
    expect(store.resolve(key('k', { metaKey: true }))).toBeNull();
    expect(store.resolve(key('p', { metaKey: true }))).toBe('command-palette');
    expect(store.resolve(key('r', { metaKey: true }))).toBeNull();
  });

  it('loads nothing saved, or unreadable JSON, as no overrides', async () => {
    mockInvoke.mockResolvedValue(null);
    const store = new KeybindingsStore();
    await store.load();
    expect(store.overrides).toEqual({});
    expect(store.loaded).toBe(true);

    mockInvoke.mockResolvedValue('{not json');
    store.overrides = { refresh: '' };
    await store.load();
    expect(store.overrides).toEqual({});
  });

  it('rebinds and persists; reset and resetAll restore the defaults', async () => {
    const store = new KeybindingsStore();
    await store.rebind('refresh', 'Mod+Shift+r');
    expect(store.chordFor('refresh')).toBe('Mod+Shift+r');
    expect(lastSaved()).toEqual({ refresh: 'Mod+Shift+r' });

    await store.rebind('command-palette', '');
    expect(store.chordFor('command-palette')).toBeNull();
    expect(lastSaved()).toEqual({ refresh: 'Mod+Shift+r', 'command-palette': '' });

    await store.reset('refresh');
    expect(store.chordFor('refresh')).toBe('Mod+r');
    expect(lastSaved()).toEqual({ 'command-palette': '' });

    await store.resetAll();
    expect(store.chordFor('command-palette')).toBe('Mod+k');
    expect(lastSaved()).toEqual({});
  });

  it('keeps an edit in memory when saving fails', async () => {
    mockInvoke.mockRejectedValue(new Error('disk full'));
    const store = new KeybindingsStore();
    await expect(store.rebind('refresh', 'F5')).resolves.toBeUndefined();
    expect(store.chordFor('refresh')).toBe('F5');
  });

  it('reports the command a chord would clash with, ignoring the one being edited', async () => {
    const store = new KeybindingsStore();
    expect(store.conflictFor('Mod+k', 'refresh')).toBe('command-palette');
    expect(store.conflictFor('Mod+k', 'command-palette')).toBeNull();
    expect(store.conflictFor('Mod+F13', 'refresh')).toBeNull();
    // An unbound command no longer clashes.
    await store.rebind('command-palette', '');
    expect(store.conflictFor('Mod+k', 'refresh')).toBeNull();
  });

  it('builds the lookup once, not on every key press, and again after a rebind', async () => {
    const store = new KeybindingsStore();
    const first = store.bindings;
    store.resolve(key('k', { metaKey: true }));
    store.resolve(key('k', { metaKey: true }));
    expect(store.bindings).toBe(first);
    await store.rebind('command-palette', 'Mod+j');
    expect(store.bindings).not.toBe(first);
    expect(store.resolve(key('j', { metaKey: true }))).toBe('command-palette');
    expect(store.resolve(key('k', { metaKey: true }))).toBeNull();
  });

  it("a view's own keys (scoped) aren't run globally, and follow a remap", async () => {
    const store = new KeybindingsStore();
    expect(store.chordFor('unstage-file')).toBe('u');
    expect(store.resolve(key('u'))).toBeNull();
    expect(store.is(key('u'), 'unstage-file')).toBe(true);
    await store.rebind('unstage-file', 'Mod+u');
    expect(store.is(key('u'), 'unstage-file')).toBe(false);
    expect(store.is(key('u', { metaKey: true }), 'unstage-file')).toBe(true);
    expect(store.is(key('F2'), 'rename-item')).toBe(true);
    expect(store.is(key('p', { metaKey: true }), 'pin-branch')).toBe(true);
  });

  it('a remap saved under an old command id carries over to the new one', async () => {
    mockInvoke.mockImplementation(async (cmd) =>
      cmd === 'get_setting' ? JSON.stringify({ 'toggle-projects': 'Mod+Shift+o' }) : undefined,
    );
    const store = new KeybindingsStore();
    await store.load();
    expect(store.chordFor('show-repositories')).toBe('Mod+Shift+o');
  });

  it('useKeybindings returns one store until reset', () => {
    const a = useKeybindings();
    expect(useKeybindings()).toBe(a);
    __resetKeybindingsStore();
    expect(useKeybindings()).not.toBe(a);
  });
});

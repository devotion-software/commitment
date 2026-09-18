import { describe, it, expect, beforeEach, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import {
  PreferencesStore,
  DEFAULT_PREFERENCES,
  usePreferences,
  __resetPreferencesStore,
} from './preferences.svelte';

const mockInvoke = vi.mocked(invoke);

describe('PreferencesStore', () => {
  beforeEach(() => {
    __resetPreferencesStore();
    mockInvoke.mockReset();
  });

  it('starts at the documented defaults', () => {
    const store = new PreferencesStore();
    expect(store.current).toEqual(DEFAULT_PREFERENCES);
    expect(store.allDefault).toBe(true);
    expect(store.loaded).toBe(false);
  });

  it('loads persisted preferences, merging over defaults', async () => {
    mockInvoke.mockResolvedValueOnce(JSON.stringify({ defaultView: 'history' }));
    const store = new PreferencesStore();
    await store.load();
    expect(mockInvoke).toHaveBeenCalledWith('get_setting', { key: 'preferences' });
    expect(store.current.defaultView).toBe('history');
    // Unspecified keys keep their defaults.
    expect(store.current.defaultDiffView).toBe(DEFAULT_PREFERENCES.defaultDiffView);
    expect(store.loaded).toBe(true);
  });

  it('falls back to defaults when nothing is stored', async () => {
    mockInvoke.mockResolvedValueOnce(null);
    const store = new PreferencesStore();
    await store.load();
    expect(store.current).toEqual(DEFAULT_PREFERENCES);
  });

  it('falls back to defaults on malformed JSON', async () => {
    mockInvoke.mockResolvedValueOnce('not json{');
    const store = new PreferencesStore();
    await store.load();
    expect(store.current).toEqual(DEFAULT_PREFERENCES);
    expect(store.loaded).toBe(true);
  });

  it('persists the whole blob on set', async () => {
    mockInvoke.mockResolvedValue(undefined);
    const store = new PreferencesStore();
    await store.set('defaultDiffView', 'split');
    expect(store.current.defaultDiffView).toBe('split');
    expect(mockInvoke).toHaveBeenCalledWith('set_setting', {
      key: 'preferences',
      value: JSON.stringify({ ...DEFAULT_PREFERENCES, defaultDiffView: 'split' }),
    });
  });

  it('tracks per-key and overall default state', async () => {
    mockInvoke.mockResolvedValue(undefined);
    const store = new PreferencesStore();
    expect(store.isDefault('restoreSession')).toBe(true);
    await store.set('restoreSession', false);
    expect(store.isDefault('restoreSession')).toBe(false);
    expect(store.allDefault).toBe(false);
  });

  it('resets a single key and all keys', async () => {
    mockInvoke.mockResolvedValue(undefined);
    const store = new PreferencesStore();
    await store.set('defaultView', 'history');
    await store.set('confirmBeforeDiscard', false);
    await store.reset('defaultView');
    expect(store.current.defaultView).toBe(DEFAULT_PREFERENCES.defaultView);
    await store.resetAll();
    expect(store.current).toEqual(DEFAULT_PREFERENCES);
  });

  it('usePreferences returns a shared singleton', () => {
    expect(usePreferences()).toBe(usePreferences());
  });
});

import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { invoke as tauriInvoke } from '@tauri-apps/api/core';
import { ActivityStore, SHOW_DELAY_MS, useActivity, __resetActivityStore } from './activity.svelte';
import { invoke } from '$lib/commands/invoke';

describe('ActivityStore', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('shows only once something has been loading for a moment', () => {
    const a = new ActivityStore();
    a.begin();
    expect(a.visible).toBe(false);
    vi.advanceTimersByTime(SHOW_DELAY_MS);
    expect(a.visible).toBe(true);
    a.end();
    expect(a.visible).toBe(false);
  });

  it('a quick call never shows the bar', () => {
    const a = new ActivityStore();
    a.begin();
    a.end();
    vi.advanceTimersByTime(SHOW_DELAY_MS * 2);
    expect(a.visible).toBe(false);
  });

  it('stays on until the last overlapping call ends', () => {
    const a = new ActivityStore();
    a.begin();
    a.begin();
    vi.advanceTimersByTime(SHOW_DELAY_MS);
    a.end();
    expect(a.visible).toBe(true);
    a.end();
    expect(a.visible).toBe(false);
    a.end(); // An extra end never goes negative.
    expect(a.pending).toBe(0);
  });

  it('track counts a failing call too', async () => {
    const a = new ActivityStore();
    await expect(a.track(() => Promise.reject(new Error('no')))).rejects.toThrow('no');
    expect(a.pending).toBe(0);
  });
});

describe('invoke', () => {
  beforeEach(() => __resetActivityStore());

  it('counts every backend call while it is in flight', async () => {
    let resolve!: (v: unknown) => void;
    vi.mocked(tauriInvoke).mockReturnValueOnce(new Promise((r) => (resolve = r)));
    const call = invoke('get_status', { path: '/r' });
    expect(useActivity().pending).toBe(1);
    resolve('ok');
    await expect(call).resolves.toBe('ok');
    expect(useActivity().pending).toBe(0);
  });

  it('leaves background polls out', async () => {
    vi.mocked(tauriInvoke).mockReturnValueOnce(new Promise(() => {}));
    void invoke('oauth_device_flow_poll');
    expect(useActivity().pending).toBe(0);
  });
});

import { describe, it, expect } from 'vitest';
import { fullTime } from './time';

describe('fullTime', () => {
  it('is the exact local date and time as DD/MM/YYYY HH:mm', () => {
    const t = new Date(2026, 11, 2, 9, 5, 42).getTime() / 1000;
    expect(fullTime(t)).toBe('02/12/2026 09:05');
  });
});

describe('Settings › Exact Dates and Times', () => {
  it('shows every time as DD/MM/YY HH:mm when on, relative when off', async () => {
    const { relTime, shortTime, historyTime } = await import('./time');
    const { usePreferences, __resetPreferencesStore } =
      await import('$lib/stores/preferences.svelte');
    __resetPreferencesStore();
    const t = Math.floor(new Date(2026, 10, 3, 9, 5).getTime() / 1000);
    const now = new Date(2026, 10, 3, 9, 10);
    expect(relTime(t, now.getTime())).toBe('5m ago');
    expect(historyTime(t, now)).not.toBe('03/11/26 09:05');
    usePreferences().current = { ...usePreferences().current, absoluteTimes: true };
    expect(relTime(t, now.getTime())).toBe('03/11/26 09:05');
    expect(shortTime(t, now)).toBe('03/11/26 09:05');
    expect(historyTime(t, now)).toBe('03/11/26 09:05');
    __resetPreferencesStore();
  });
});

describe('timeTip', () => {
  it('is the exact time, or how long ago when lists show exact times', async () => {
    const { timeTip, fullTime } = await import('./time');
    const { usePreferences, __resetPreferencesStore } =
      await import('$lib/stores/preferences.svelte');
    __resetPreferencesStore();
    const t = Math.floor(Date.now() / 1000) - 3 * 3600;
    expect(timeTip(t)).toBe(fullTime(t));
    usePreferences().current = { ...usePreferences().current, absoluteTimes: true };
    expect(timeTip(t)).toBe('3h ago');
    __resetPreferencesStore();
  });
});

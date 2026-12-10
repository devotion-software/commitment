import { describe, it, expect, afterEach } from 'vitest';
import { personName } from './people';
import { usePreferences, __resetPreferencesStore } from '$lib/stores/preferences.svelte';

describe('personName (Settings › First Names Only)', () => {
  afterEach(() => __resetPreferencesStore());

  it('is the full name by default', () => {
    expect(personName('Joe Herbert')).toBe('Joe Herbert');
  });

  it('is the first word when on; a single name or login stays as it is', () => {
    usePreferences().current = { ...usePreferences().current, firstNamesOnly: true };
    expect(personName('Joe Herbert')).toBe('Joe');
    expect(personName('  Priya  Raman Iyer ')).toBe('Priya');
    expect(personName('octocat')).toBe('octocat');
    expect(personName('')).toBe('');
  });
});

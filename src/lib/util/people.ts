import { usePreferences } from '$lib/stores/preferences.svelte';

/**
 * A person's name as shown: their first name only when Settings › First
 * Names Only is on ("Joe Herbert" → "Joe"), else as given. Reactive (reads
 * the preferences), so lists redraw when the setting changes.
 */
export function personName(name: string): string {
  if (!usePreferences().current.firstNamesOnly) return name;
  return name.trim().split(/\s+/)[0] || name;
}

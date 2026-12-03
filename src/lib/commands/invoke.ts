import { invoke as tauriInvoke, type InvokeArgs } from '@tauri-apps/api/core';
import { useActivity } from '$lib/stores/activity.svelte';

/** Commands that run on a timer in the background with their own waiting UI;
 *  they would keep the loading bar on for no visible reason. */
const QUIET = new Set(['oauth_device_flow_poll', 'set_tray_status']);

/**
 * Tauri's `invoke`, counted as activity so the loading bar under the title bar
 * shows while any backend call is in flight. Every command module imports
 * this instead of `@tauri-apps/api/core`.
 */
export function invoke<T>(cmd: string, args?: InvokeArgs): Promise<T> {
  if (QUIET.has(cmd)) return tauriInvoke<T>(cmd, args);
  return useActivity().track(() => tauriInvoke<T>(cmd, args));
}

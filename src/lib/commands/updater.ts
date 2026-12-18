import { describeError } from '$lib/errors';
import { check } from '@tauri-apps/plugin-updater';
import { relaunch } from '@tauri-apps/plugin-process';

/** Outcome of an update check for the UI. */
export type UpdateCheckResult =
  | { status: 'upToDate' }
  | { status: 'available'; version: string; install: () => Promise<void> }
  | { status: 'error'; message: string };

/**
 * Check GitHub Releases for a newer signed build. Returns a structured result so
 * the UI can prompt before installing. `install()` downloads, applies and
 * relaunches.
 */
export async function checkForUpdates(): Promise<UpdateCheckResult> {
  try {
    const update = await check();
    if (!update) return { status: 'upToDate' };
    return {
      status: 'available',
      version: update.version,
      install: async () => {
        await update.downloadAndInstall();
        await relaunch();
      },
    };
  } catch (e) {
    return { status: 'error', message: describeError(e).message };
  }
}

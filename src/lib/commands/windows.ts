/**
 * Repository windows: one repository per window, any number of windows.
 * Rust keeps which window shows what (see `windows.rs`).
 */
import { invoke } from './invoke';
import { listen, type EventCallback, type UnlistenFn } from '@tauri-apps/api/event';

export interface ThisWindow {
  label: string;
  /** The app's first window: it restores the saved session. */
  main: boolean;
  /** The repository it was opened for (a new window), if any. */
  repo: string | null;
}

export function thisWindow(): Promise<ThisWindow> {
  return invoke<ThisWindow>('this_window');
}

/** Say what this window shows. False when another window already shows that
 *  repository: it's brought forward, and this one should show something
 *  else. */
export function setWindowRepo(path: string | null): Promise<boolean> {
  return invoke<boolean>('set_window_repo', { path });
}

/** Bring forward another window showing `path`; false when there's none. */
export function focusWindowShowing(path: string): Promise<boolean> {
  return invoke<boolean>('focus_window_showing', { path });
}

/** Open `path` (or the Repositories page) in a new window, or bring forward
 *  the one already showing it. */
export function openWindow(path: string | null = null): Promise<string> {
  return invoke<string>('open_window', { path });
}

/** Bring back the windows open when the app last quit. */
export function restoreWindows(): Promise<void> {
  return invoke('restore_windows');
}

/** Listen for an event meant for this window (menu selections, the menu
 *  bar's "open"): a plain `listen` hears those meant for every window. */
export async function listenHere<T>(event: string, handler: EventCallback<T>): Promise<UnlistenFn> {
  try {
    const { getCurrentWebviewWindow } = await import('@tauri-apps/api/webviewWindow');
    return await getCurrentWebviewWindow().listen<T>(event, handler);
  } catch {
    // Outside Tauri (tests): every event is this window's.
    return listen<T>(event, handler);
  }
}

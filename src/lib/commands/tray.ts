import { invoke } from './invoke';

/** The repository open in the window, for the menu bar icon. */
export interface TrayRepo {
  path: string;
  name: string;
  branch: string | null;
  upstream: string | null;
  ahead: number;
  behind: number;
}

/** Tell the menu bar which repository is open (null: none) and where its
 *  branch stands, so it can show ↑push ↓pull beside the icon. */
export function setTrayStatus(active: TrayRepo | null): Promise<void> {
  return invoke('set_tray_status', { active });
}

/** One saved repository in the menu bar popover. */
export interface TrayRepoSummary {
  path: string;
  name: string;
  /** False when it can't be read (moved or deleted). */
  readable: boolean;
  branch: string | null;
  detached: boolean;
  hasUpstream: boolean;
  /** Its remote branch is gone (usually deleted after its pull request). */
  upstreamGone: boolean;
  /** …and everything on it is already in the main branch. */
  merged: boolean;
  ahead: number;
  behind: number;
  changes: number;
  /** The one open in the window. */
  open: boolean;
}

export function trayRepos(): Promise<TrayRepoSummary[]> {
  return invoke<TrayRepoSummary[]>('tray_repos');
}

/** Something chosen in the popover (it closes either way). */
export function trayAction(
  action: 'open' | 'show' | 'check' | 'quit' | 'close',
  path?: string,
): Promise<void> {
  return invoke('tray_action', { action, path: path ?? null });
}

/** Size the popover window to its content. */
export function trayFit(height: number): Promise<void> {
  return invoke('tray_fit', { height });
}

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

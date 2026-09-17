import { invoke } from '@tauri-apps/api/core';

export function getNotificationOptin(path: string): Promise<boolean> {
  return invoke<boolean>('get_notification_optin', { path });
}

export function setNotificationOptin(path: string, enabled: boolean): Promise<void> {
  return invoke('set_notification_optin', { path, enabled });
}

export function pollNow(): Promise<void> {
  return invoke('poll_now');
}

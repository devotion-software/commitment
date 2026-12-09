import { invoke } from './invoke';

export function getNotificationOptin(path: string): Promise<boolean> {
  return invoke<boolean>('get_notification_optin', { path });
}

export function setNotificationOptin(path: string, enabled: boolean): Promise<void> {
  return invoke('set_notification_optin', { path, enabled });
}

/** Which kinds of notification are on (all repositories). */
export interface NotifyKinds {
  ciFailed: boolean;
  ciPassed: boolean;
  newCommits: boolean;
  comments: boolean;
  newPr: boolean;
  prClosed: boolean;
}

export function getNotifyKinds(): Promise<NotifyKinds> {
  return invoke<NotifyKinds>('get_notify_kinds');
}

export function setNotifyKinds(kinds: NotifyKinds): Promise<void> {
  return invoke('set_notify_kinds', { kinds });
}

export function pollNow(): Promise<void> {
  return invoke('poll_now');
}

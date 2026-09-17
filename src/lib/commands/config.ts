import { invoke } from '@tauri-apps/api/core';

/** A single restored tab (mirrors Rust `SessionTab`). */
export interface SessionTab {
  path: string;
  name: string;
}

/** Persisted workspace session (mirrors Rust `SessionState`). */
export interface SessionState {
  tabs: SessionTab[];
  activePath: string | null;
}

/** An entry in the recently-opened repositories list. */
export interface RecentRepo {
  path: string;
  name: string;
  lastOpened: number;
}

export function loadSession(): Promise<SessionState> {
  return invoke<SessionState>('load_session');
}

export function saveSession(session: SessionState): Promise<void> {
  return invoke('save_session', { session });
}

export function listRecentRepos(limit = 20): Promise<RecentRepo[]> {
  return invoke<RecentRepo[]>('list_recent_repos', { limit });
}

export function removeRecentRepo(path: string): Promise<void> {
  return invoke('remove_recent_repo', { path });
}

export function getSetting(key: string): Promise<string | null> {
  return invoke<string | null>('get_setting', { key });
}

export function setSetting(key: string, value: string): Promise<void> {
  return invoke('set_setting', { key, value });
}

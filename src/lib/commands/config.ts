import { invoke } from './invoke';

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

/** A saved project (mirrors Rust `RecentRepo`). */
export interface RecentRepo {
  path: string;
  name: string;
  lastOpened: number;
  /** Folder id this project belongs to, or null when ungrouped. */
  groupId: number | null;
  /** Manual ordering within its folder. */
  sortOrder: number;
}

/** A user-defined folder projects can be organised into (mirrors Rust `ProjectGroup`). */
export interface ProjectGroup {
  id: number;
  name: string;
  sortOrder: number;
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

export function listProjectGroups(): Promise<ProjectGroup[]> {
  return invoke<ProjectGroup[]>('list_project_groups');
}

export function createProjectGroup(name: string): Promise<number> {
  return invoke<number>('create_project_group', { name });
}

export function renameProjectGroup(id: number, name: string): Promise<void> {
  return invoke('rename_project_group', { id, name });
}

export function deleteProjectGroup(id: number): Promise<void> {
  return invoke('delete_project_group', { id });
}

export function setProjectGroupOrder(id: number, sortOrder: number): Promise<void> {
  return invoke('set_project_group_order', { id, sortOrder });
}

export function setRepoGroup(
  path: string,
  groupId: number | null,
  sortOrder: number,
): Promise<void> {
  return invoke('set_repo_group', { path, groupId, sortOrder });
}

export function getSetting(key: string): Promise<string | null> {
  return invoke<string | null>('get_setting', { key });
}

export function setSetting(key: string, value: string): Promise<void> {
  return invoke('set_setting', { key, value });
}

/** Word and key the native menu's items (from the keymap). */
export function setMenuItems(
  items: { id: string; text: string; accelerator: string | null }[],
): Promise<void> {
  return invoke('set_menu_items', { items });
}

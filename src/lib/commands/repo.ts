import { invoke } from './invoke';
import { open } from '@tauri-apps/plugin-dialog';

/** Prompt the user to pick a repository directory. Returns the chosen path,
 *  or null if cancelled. */
export async function openRepoDialog(): Promise<string | null> {
  const selected = await open({ directory: true, multiple: false, title: 'Open Repository' });
  if (typeof selected === 'string') return selected;
  return null;
}

/** Validate + register a repository at `path`, returning its canonical path.
 *  Delegates to the Rust `open_repo` command (see src-tauri git module). */
export async function openRepo(path: string): Promise<string> {
  return invoke<string>('open_repo', { path });
}

/** Search `path` and its ancestors for an enclosing repository without opening
 *  it. Returns the canonical path of the parent repo, or null if none exists. */
export async function findParentRepo(path: string): Promise<string | null> {
  return invoke<string | null>('find_parent_repo', { path });
}

/** Clone `url` into `dest` and register it, returning the working-dir path. */
export async function cloneRepo(url: string, dest: string): Promise<string> {
  return invoke<string>('clone_repo', { url, dest });
}

/** Initialise a new repository at `path` and register it. */
export async function initRepo(path: string): Promise<string> {
  return invoke<string>('init_repo', { path });
}

/** Make `path`, a folder that isn't a repository, a copy of the remote at
 *  `url` — git init, add origin, fetch, switch to its default branch —
 *  keeping its files as they are, and register it. */
export async function linkFolderToRemote(path: string, url: string): Promise<string> {
  return invoke<string>('link_folder_to_remote', { path, url });
}

/** Why the open repo at `path` isn't watched for file changes (so the app
 *  checks it itself), or null when it is. */
export async function watchFailure(path: string): Promise<string | null> {
  return (await invoke<string | null>('watch_failure', { path })) ?? null;
}

/** Release backend resources for a repo when its tab closes. */
export async function closeRepo(path: string): Promise<void> {
  await invoke('close_repo', { path });
}

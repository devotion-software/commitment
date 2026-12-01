/**
 * Unsent commit messages, one per repository. Kept outside the per-repo store
 * (which is disposed when a project is closed) and persisted to localStorage,
 * so a half-written message survives switching views, branches or projects,
 * and restarting the app.
 */

const STORAGE_KEY = 'commitment_commit_drafts';

function readAll(): Record<string, string> {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    const parsed = raw ? (JSON.parse(raw) as unknown) : null;
    return parsed && typeof parsed === 'object' ? (parsed as Record<string, string>) : {};
  } catch {
    return {};
  }
}

/** The saved draft for `repoPath`, or '' when there is none. */
export function getCommitDraft(repoPath: string): string {
  const value = readAll()[repoPath];
  return typeof value === 'string' ? value : '';
}

/** Save (or, for an empty/whitespace message, clear) the draft for `repoPath`. */
export function setCommitDraft(repoPath: string, message: string): void {
  const all = readAll();
  if (message.trim()) all[repoPath] = message;
  else delete all[repoPath];
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(all));
  } catch {
    // Storage unavailable — the draft just won't outlive this view.
  }
}

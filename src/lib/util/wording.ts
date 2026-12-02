//! Plain-words helpers for the redesign (SPEC §12).

import type { FileStatus, RemoteInfo } from '$lib/types';

/** "GitHub", "GitLab" or "Bitbucket" from a remote URL, else null. */
export function forgeFromUrl(url: string): 'GitHub' | 'GitLab' | 'Bitbucket' | null {
  const host = (
    /^[\w.-]+@([^:/]+):/.exec(url)?.[1] ??
    /^[a-z+]+:\/\/(?:[^@/]+@)?([^/:]+)/i.exec(url)?.[1] ??
    ''
  ).toLowerCase();
  if (host.includes('github')) return 'GitHub';
  if (host.includes('gitlab')) return 'GitLab';
  if (host.includes('bitbucket')) return 'Bitbucket';
  return null;
}

/**
 * What to call the place the branch is pushed to: the forge of its upstream's
 * remote ("GitHub"), else that remote's name ("origin"), else "the remote".
 */
export function remoteLabel(remotes: RemoteInfo[], upstream: string | null | undefined): string {
  const name = upstream?.split('/')[0];
  const remote =
    remotes.find((r) => r.name === name) ?? remotes.find((r) => r.name === 'origin') ?? remotes[0];
  if (!remote) return 'the remote';
  return forgeFromUrl(remote.url) ?? remote.name;
}

/** Split a repo-relative path into its file name and directory. */
export function fileParts(path: string): { name: string; dir: string } {
  const i = path.lastIndexOf('/');
  return i < 0 ? { name: path, dir: '' } : { name: path.slice(i + 1), dir: path.slice(0, i) };
}

export type StatusTone = 'warning' | 'success' | 'danger' | 'muted';

/** The status word shown on a file row: Edited / New / Deleted / … */
export function statusWord(status: FileStatus): { label: string; tone: StatusTone } {
  switch (status) {
    case 'new':
      return { label: 'New', tone: 'success' };
    case 'deleted':
      return { label: 'Deleted', tone: 'danger' };
    case 'renamed':
      return { label: 'Renamed', tone: 'warning' };
    case 'conflicted':
      return { label: 'Conflict', tone: 'danger' };
    case 'typechange':
      return { label: 'Changed', tone: 'warning' };
    case 'ignored':
      return { label: 'Ignored', tone: 'muted' };
    default:
      return { label: 'Edited', tone: 'warning' };
  }
}

/** "1 file" / "3 files". */
export function plural(n: number, one: string, many = `${one}s`): string {
  return `${n} ${n === 1 ? one : many}`;
}

/** "this Mac" on macOS, "this computer" elsewhere (SPEC §12). */
export function thisComputer(): string {
  const platform =
    typeof navigator === 'undefined' ? '' : navigator.platform || navigator.userAgent;
  return /Mac/i.test(platform) ? 'this Mac' : 'this computer';
}

/** A remote's web address (`https://host/owner/repo`) from its git URL. */
export function webUrl(remoteUrl: string): string | null {
  const url = remoteUrl.trim().replace(/\.git$/, '');
  const scp = /^[\w.-]+@([^:/]+):(.+)$/.exec(url);
  if (scp) return `https://${scp[1]}/${scp[2]}`;
  const m = /^(?:https?|ssh|git):\/\/(?:[^@/]+@)?([^/:]+)(?::\d+)?\/(.+)$/i.exec(url);
  return m ? `https://${m[1]}/${m[2]}` : null;
}

/** The forge's "new pull request" page for `branch` into `base`, if known. */
export function newPullRequestUrl(remoteUrl: string, branch: string, base: string): string | null {
  const web = webUrl(remoteUrl);
  if (!web) return null;
  const e = encodeURIComponent;
  switch (forgeFromUrl(remoteUrl)) {
    case 'GitHub':
      return `${web}/compare/${e(base)}...${e(branch)}?expand=1`;
    case 'GitLab':
      return `${web}/-/merge_requests/new?merge_request%5Bsource_branch%5D=${e(branch)}&merge_request%5Btarget_branch%5D=${e(base)}`;
    case 'Bitbucket':
      return `${web}/pull-requests/new?source=${e(branch)}&dest=${e(base)}`;
    default:
      return null;
  }
}

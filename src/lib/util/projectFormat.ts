/** Formatting helpers for the Repositories page's cards and rows. */

import type { ProjectInfo } from '$lib/types';
import { forgeFromUrl, plural } from '$lib/util/wording';

/** `12`, `1.2k`, `34k`, `1.5M`. */
export function compactNumber(n: number): string {
  if (n < 1000) return String(n);
  if (n < 10_000) return `${(n / 1000).toFixed(1).replace(/\.0$/, '')}k`;
  if (n < 1_000_000) return `${Math.round(n / 1000)}k`;
  return `${(n / 1_000_000).toFixed(1).replace(/\.0$/, '')}M`;
}

/** Shorten a home-directory path to `~/…`. */
export function tildePath(path: string): string {
  return path
    .replace(/^\/(?:Users|home)\/[^/]+(?=\/|$)/, '~')
    .replace(/^[A-Z]:\\Users\\[^\\]+/i, '~');
}

/**
 * A remote URL as `host/owner/repo`: drops the scheme, credentials, `git@`
 * and a trailing `.git`. Local paths come back unchanged.
 */
export function shortRemote(url: string): string {
  let u = url.trim();
  const scp = u.match(/^[\w.-]+@([^:/]+):(.+)$/); // git@github.com:owner/repo.git
  if (scp) u = `${scp[1]}/${scp[2]}`;
  else u = u.replace(/^[a-z+]+:\/\//i, '').replace(/^[^@/]+@/, '');
  return u.replace(/\.git$/, '').replace(/\/$/, '');
}

// ── A repository's state, as the Repositories page shows it ─────────────────

export type PillTone = 'warning' | 'accent' | 'info' | 'success' | 'danger' | 'muted';
export type Pill = { label: string; tone: PillTone };

/** Its state in plain words: conflicts, uncommitted files, commits to push or
 *  pull, its branch on the remote; "Clean · up to date" when there's none. */
export function projectPills(i: ProjectInfo): Pill[] {
  const out: Pill[] = [];
  const uncommitted = i.staged + i.modified + i.untracked;
  if (i.conflicted)
    out.push({ label: `${plural(i.conflicted, 'conflicted file')}`, tone: 'danger' });
  if (uncommitted)
    out.push({ label: `${plural(uncommitted, 'uncommitted file')}`, tone: 'warning' });
  if (i.ahead && i.behind) out.push({ label: 'Both sides changed', tone: 'danger' });
  if (i.ahead) out.push({ label: `↑ ${i.ahead} to push`, tone: 'accent' });
  if (i.behind) out.push({ label: `↓ ${i.behind} to pull`, tone: 'info' });
  const forge = i.remotes.length
    ? (forgeFromUrl(i.remotes[0].url) ?? i.remotes[0].name)
    : 'the remote';
  if (i.detached) out.push({ label: 'Not on a branch', tone: 'muted' });
  else if (i.upstreamGone && i.mergedInto)
    out.push({ label: `Merged · deleted on ${forge}`, tone: 'success' });
  else if (i.upstreamGone) out.push({ label: `Branch deleted on ${forge}`, tone: 'warning' });
  else if (!i.upstream && i.remotes.length)
    out.push({ label: `Branch not on ${forge} yet`, tone: 'danger' });
  if (!out.length) out.push({ label: 'Clean · up to date', tone: 'success' });
  return out;
}

/** Behind its upstream: offer Pull in place of Fetch. */
export function canPullProject(i: ProjectInfo | null): boolean {
  return !!i?.upstream && i.behind > 0;
}

/** Commits its remote hasn't got (and none to pull first): Push. A branch
 *  that tracks nothing but has somewhere to go: Publish. */
export function canPushProject(i: ProjectInfo | null): boolean {
  return !!i?.branch && !!i.remotes.length && (i.upstream ? i.ahead > 0 && !i.behind : true);
}

/** The remote a branch with no upstream would be published to. */
export function publishRemote(i: ProjectInfo): string | undefined {
  return i.remotes.some((r) => r.name === 'origin') ? 'origin' : i.remotes[0]?.name;
}

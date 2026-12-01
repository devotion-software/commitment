/** Formatting helpers for the full-size projects page cards. */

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

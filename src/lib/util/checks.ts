import type { CiStatus } from '$lib/types';

export type ChecksTone = 'bad' | 'wait' | 'ok';

/** "✕ 11 of 12 checks passed" / "✕ All checks failed" / "◐ 8 of 12 done · 4
 *  running" / "✓ All checks passed" — null when there are no checks (skipped ones don't count). */
export function checksSummary(c: CiStatus | null): { text: string; tone: ChecksTone } | null {
  const all = (c?.checks ?? []).filter((x) => x.status !== 'skipped');
  if (!all.length) return null;
  const failed = all.filter((x) => x.status === 'failure').length;
  const pending = all.filter((x) => x.status === 'pending').length;
  const ok = all.length - failed - pending;
  if (failed === all.length)
    return { text: all.length === 1 ? '✕ Check failed' : '✕ All checks failed', tone: 'bad' };
  if (failed) return { text: `✕ ${ok} of ${all.length} checks passed`, tone: 'bad' };
  if (pending)
    return {
      text: `◐ ${all.length - pending} of ${all.length} done · ${pending} running`,
      tone: 'wait',
    };
  return { text: all.length === 1 ? '✓ Check passed' : '✓ All checks passed', tone: 'ok' };
}

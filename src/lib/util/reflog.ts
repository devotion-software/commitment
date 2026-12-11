/**
 * Reflog steps in plain words: "Commit “Fix login”", "Rebase", "Merge
 * feature", "Switched from main to fix"… for the Reflog dialog and Undo last
 * operation.
 */
import type { ReflogEntry } from '$lib/commands/git';

const quote = (s: string) => `“${s}”`;

export function describeStep(e: ReflogEntry): string {
  const a = e.action;
  const d = e.detail;
  if (a === 'commit' || a === 'commit (initial)') return `Commit ${quote(d || e.summary)}`;
  if (a === 'commit (amend)') return `Amend ${quote(d || e.summary)}`;
  if (a === 'commit (merge)') return `Merge commit ${quote(d || e.summary)}`;
  if (a === 'checkout') {
    const m = /^moving from (.+) to (.+)$/.exec(d);
    return m ? `Switched from ${m[1]} to ${m[2]}` : 'Switched branch';
  }
  if (a === 'reset') return 'Reset';
  if (a === 'restore') return 'Restored from the reflog';
  if (a.startsWith('rebase')) return a.includes('finish') ? 'Rebase finished' : 'Rebase';
  if (a.startsWith('merge '))
    return `Merge ${a.slice(6)}${d.includes('fast-forward') ? ' (fast-forward)' : ''}`;
  if (a.startsWith('pull')) return 'Pull';
  if (a === 'cherry-pick') return `Copy ${quote(d || e.summary)}`;
  if (a === 'revert') return `Revert ${quote(d || e.summary)}`;
  if (a.startsWith('branch')) return 'Branch created';
  if (a === 'push' || a.startsWith('update by push')) return 'Push';
  if (a.startsWith('fetch')) return 'Fetch';
  if (!a) return 'Moved';
  return a.charAt(0).toUpperCase() + a.slice(1) + (d ? `: ${d}` : '');
}

/**
 * The reflog: steps in plain words, Undo last operation (with Undo to redo),
 * and the Reflog dialog's Restore to here.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor, within } from '@testing-library/svelte';

const A = 'a'.repeat(40);
const B = 'b'.repeat(40);
const C = 'c'.repeat(40);
const step = (index: number, oid: string, oldOid: string | null, action: string, detail = '') => ({
  index,
  oid,
  oldOid,
  action,
  detail,
  summary: `at ${oid[0]}`,
  timestamp: 1,
});

vi.mock('$lib/commands/git', async (orig) => ({
  ...(await orig<typeof import('$lib/commands/git')>()),
  reflog: vi.fn(async () => [
    step(0, C, B, 'rebase (finish)', 'refs/heads/main onto x'),
    step(1, B, A, 'commit', 'Add login'),
    step(2, A, null, 'commit (initial)', 'Start'),
  ]),
  lastOperation: vi.fn(async () => ({
    branch: 'main',
    entry: step(0, C, B, 'commit (amend)', 'Fix login'),
    keepsChanges: true,
  })),
  restoreRef: vi.fn(async () => {}),
}));

import ReflogDialog from '$lib/components/ReflogDialog.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';
import { useToast } from '$lib/stores/toast.svelte';
import { undoLastOperationWithNotice } from '$lib/util/undoNotice';
import { describeStep } from '$lib/util/reflog';
import * as git from '$lib/commands/git';

describe('Reflog', () => {
  beforeEach(() => vi.clearAllMocks());

  it('says each step in plain words', () => {
    expect(describeStep(step(0, A, B, 'commit', 'Fix'))).toBe('Commit “Fix”');
    expect(describeStep(step(0, A, B, 'checkout', 'moving from main to fix'))).toBe(
      'Switched from main to fix',
    );
    expect(describeStep(step(0, A, B, 'merge feature', 'Fast-forward'))).toBe('Merge feature');
    expect(describeStep(step(0, A, B, 'rebase (finish)', 'x'))).toBe('Rebase finished');
    expect(describeStep(step(0, A, B, 'reset', 'moving to HEAD~1'))).toBe('Reset');
  });

  it('Undo last operation puts the branch back, and its Undo redoes it', async () => {
    const repo = new RepoStore('/repo');
    const toast = useToast();
    await undoLastOperationWithNotice(toast, repo);
    expect(git.restoreRef).toHaveBeenCalledWith('/repo', 'main', B, true);
    const notice = toast.toasts.at(-1)!;
    expect(notice.message).toBe('Undid Amend “Fix login”: its changes are staged.');
    notice.action!.onClick();
    await waitFor(() => expect(git.restoreRef).toHaveBeenLastCalledWith('/repo', 'main', C, true));
  });

  it('lists the steps, and Enter restores to one after confirming', async () => {
    const repo = new RepoStore('/repo');
    render(ReflogDialog, { props: { repo } });
    repo.reflogOpen = 'feature';
    const list = await screen.findByRole('listbox', { name: 'Steps, newest first' });
    expect(git.reflog).toHaveBeenCalledWith('/repo', 'feature');
    const rows = within(list).getAllByRole('option');
    expect(rows.map((r) => r.getAttribute('aria-label'))).toEqual([
      expect.stringMatching(/^Rebase finished, .*where it is now$/),
      expect.stringMatching(/^Commit “Add login”/),
      expect.stringMatching(/^Commit “Start”/),
    ]);
    await waitFor(() => expect(rows[0]).toHaveFocus());
    await fireEvent.keyDown(rows[0], { key: 'ArrowDown' });
    await fireEvent.keyDown(rows[1], { key: 'Enter' });
    // Not checked out: only the branch moves.
    expect(screen.getByText(/Only the branch moves; your files stay/)).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: /^Restore$/ }));
    await waitFor(() => expect(git.restoreRef).toHaveBeenCalledWith('/repo', 'feature', B, false));
  });
});

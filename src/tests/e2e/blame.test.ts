/**
 * Blame: each run of lines shows the commit that last changed it; Enter
 * shows that commit in History and closes the dialog.
 */
import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';

vi.mock('$lib/commands/git', async (orig) => ({
  ...(await orig<typeof import('$lib/commands/git')>()),
  blameFile: vi.fn(async () => ({
    path: 'a.txt',
    at: 'c'.repeat(40),
    lines: ['one', 'TWO', 'three'],
    hunks: [
      {
        start: 1,
        lines: 1,
        oid: 'a'.repeat(40),
        shortOid: 'aaaaaaa',
        summary: 'First',
        author: 'Sam',
        timestamp: 1,
      },
      {
        start: 2,
        lines: 1,
        oid: 'b'.repeat(40),
        shortOid: 'bbbbbbb',
        summary: 'Second',
        author: 'Kim',
        timestamp: 2,
      },
      {
        start: 3,
        lines: 1,
        oid: 'a'.repeat(40),
        shortOid: 'aaaaaaa',
        summary: 'First',
        author: 'Sam',
        timestamp: 1,
      },
    ],
  })),
}));

import BlameDialog from '$lib/components/BlameDialog.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';
import * as git from '$lib/commands/git';

describe('Blame', () => {
  it('shows who changed each run of lines, and Enter shows the commit', async () => {
    const repo = new RepoStore('/repo');
    const reveal = vi.spyOn(repo.history, 'revealCommit').mockResolvedValue();
    render(BlameDialog, { props: { repo } });
    repo.showBlame('a.txt', 'd'.repeat(40));
    const runs = await screen.findAllByRole('option');
    expect(git.blameFile).toHaveBeenCalledWith('/repo', 'a.txt', 'd'.repeat(40));
    expect(runs).toHaveLength(3);
    expect(runs[1]).toHaveAccessibleName(/Lines 2 to 2: bbbbbbb Second, Kim/);
    expect(screen.getByText('as of ddddddd')).toBeInTheDocument();
    await waitFor(() => expect(runs[0]).toHaveFocus());
    await fireEvent.keyDown(runs[0], { key: 'ArrowDown' });
    await fireEvent.keyDown(runs[1], { key: 'Enter' });
    await waitFor(() => expect(reveal).toHaveBeenCalledWith('b'.repeat(40)));
    expect(repo.blaming).toBeNull();
  });
});

/**
 * History's search: text, path and changed content over the whole history;
 * results replace the list, and Enter shows a commit in History.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor, within } from '@testing-library/svelte';

vi.mock('$lib/commands/git', async (orig) => ({
  ...(await orig<typeof import('$lib/commands/git')>()),
  searchHistory: vi.fn(async () => ({
    commits: [
      {
        oid: 'a'.repeat(40),
        shortOid: 'aaaaaaa',
        summary: 'Fix the login bug',
        body: '',
        author: 'Sam',
        authorEmail: 's@x',
        timestamp: 1,
        parents: [],
      },
      {
        oid: 'b'.repeat(40),
        shortOid: 'bbbbbbb',
        summary: 'Login page',
        body: '',
        author: 'Kim',
        authorEmail: 'k@x',
        timestamp: 1,
        parents: [],
      },
    ],
    scanned: 12000,
    more: false,
  })),
}));

import HistorySearch from '$lib/components/HistorySearch.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';
import * as git from '$lib/commands/git';

describe('History search', () => {
  beforeEach(() => vi.clearAllMocks());

  it('searches as you type, with path and content options, and Enter shows a commit', async () => {
    const repo = new RepoStore('/repo');
    const reveal = vi.spyOn(repo.history, 'revealCommit').mockResolvedValue();
    render(HistorySearch, { props: { repo } });
    const box = screen.getByRole('searchbox', { name: 'Search commits' });
    await fireEvent.input(box, { target: { value: 'login' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Path & content' }));
    await fireEvent.input(screen.getByRole('textbox', { name: 'Changed a file or folder' }), {
      target: { value: 'src/auth/' },
    });
    await fireEvent.input(screen.getByRole('textbox', { name: 'Changed text' }), {
      target: { value: 'token' },
    });
    await waitFor(() =>
      expect(git.searchHistory).toHaveBeenLastCalledWith('/repo', {
        text: 'login',
        path: 'src/auth/',
        content: 'token',
        regex: false,
        allBranches: true,
        limit: 100,
      }),
    );
    // Typing quickly searches once, not per keystroke.
    expect(git.searchHistory).toHaveBeenCalledTimes(1);
    const list = await screen.findByRole('listbox', { name: 'Matching commits' });
    expect(screen.getByText(/2\s+commits match/)).toBeInTheDocument();
    expect(screen.getByText(/12,000 looked at/)).toBeInTheDocument();

    await fireEvent.keyDown(box, { key: 'ArrowDown' });
    const rows = within(list).getAllByRole('option');
    expect(rows[0]).toHaveFocus();
    await fireEvent.keyDown(rows[0], { key: 'ArrowDown' });
    await fireEvent.keyDown(rows[1], { key: 'Enter' });
    await waitFor(() => expect(reveal).toHaveBeenCalledWith('b'.repeat(40)));
    // Showing a commit puts the list back.
    expect((box as HTMLInputElement).value).toBe('');
  });
});

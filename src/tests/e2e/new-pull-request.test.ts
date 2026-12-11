/**
 * New pull request, in the app: the branch into its target, the title and
 * description filled in from its commits, Draft, and a push first when the
 * remote hasn't got the branch.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import { invoke } from '@tauri-apps/api/core';
import NewPullRequestDialog from '$lib/components/NewPullRequestDialog.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';
import type { BranchInfo, CommitInfo } from '$lib/types';

const commit = (summary: string, body = ''): CommitInfo =>
  ({
    oid: summary.padEnd(40, '0'),
    shortOid: 'abc1234',
    summary,
    body,
    author: 'Priya',
    authorEmail: 'p@example.com',
    timestamp: 1_700_000_000,
    parents: [],
  }) as CommitInfo;

const branch = (shorthand: string, isRemote: boolean, targetOid = 'a'): BranchInfo => ({
  name: shorthand,
  shorthand,
  isHead: false,
  isRemote,
  upstream: null,
  targetOid,
});

function setup(ahead: CommitInfo[], branches: BranchInfo[]) {
  vi.mocked(invoke).mockImplementation(async (cmd: string) => {
    if (cmd === 'compare_branches')
      return { aheadCommits: ahead, behindCommits: [], files: [], ahead: ahead.length } as never;
    return undefined as never;
  });
  const repo = new RepoStore('/repo');
  repo.remotes = [{ name: 'origin', url: 'https://github.com/acme/app.git' }] as never;
  repo.branches = branches;
  const create = vi
    .spyOn(repo.prs, 'createPr')
    .mockResolvedValue({ number: 42, title: 'x' } as never);
  const publish = vi.spyOn(repo, 'publishBranch').mockResolvedValue();
  vi.spyOn(repo.prs, 'loadPullRequests').mockResolvedValue();
  vi.spyOn(repo, 'setView').mockResolvedValue();
  render(NewPullRequestDialog, { repo });
  return { repo, create, publish };
}

describe('New pull request dialog', () => {
  beforeEach(() => vi.mocked(invoke).mockReset());

  it('fills in one commit’s message and opens it as a draft', async () => {
    const { repo, create, publish } = setup(
      [commit('Validate postcode format', 'Rejects blanks.')],
      [
        branch('feature/postcode', false),
        branch('origin/feature/postcode', true),
        branch('origin/main', true),
      ],
    );
    repo.prs.openNewPr('feature/postcode', 'main', 'origin');
    const title = await screen.findByDisplayValue('Validate postcode format');
    expect(title).toBeInTheDocument();
    expect(screen.getByDisplayValue('Rejects blanks.')).toBeInTheDocument();
    // The remote is up to date: no push offered.
    expect(screen.queryByLabelText('Push first')).toBeNull();
    await fireEvent.click(screen.getByLabelText('Draft'));
    await fireEvent.click(screen.getByRole('button', { name: 'Open pull request' }));
    await waitFor(() =>
      expect(create).toHaveBeenCalledWith(
        'Validate postcode format',
        'Rejects blanks.',
        'feature/postcode',
        'main',
        true,
      ),
    );
    expect(publish).not.toHaveBeenCalled();
    await waitFor(() => expect(repo.prs.newPr).toBeNull());
  });

  it('lists several commits, and pushes a branch the remote hasn’t got first', async () => {
    const { repo, create, publish } = setup(
      [commit('Second'), commit('First')],
      [branch('add-login_page', false), branch('origin/main', true)],
    );
    repo.prs.openNewPr('add-login_page', 'main', 'origin');
    expect(await screen.findByDisplayValue('Add login page')).toBeInTheDocument();
    await waitFor(() =>
      expect(
        (screen.getByRole('textbox', { name: /Description/ }) as HTMLTextAreaElement).value,
      ).toBe('- First\n- Second'),
    );
    expect(screen.getByText(/isn’t there yet/)).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: 'Open pull request' }));
    await waitFor(() => expect(create).toHaveBeenCalled());
    expect(publish).toHaveBeenCalledWith('add-login_page', 'origin');
  });

  it('keeps what you typed, and shows the forge’s error', async () => {
    const { repo, create } = setup([commit('One')], [branch('x', false), branch('origin/x', true)]);
    create.mockRejectedValueOnce({ message: 'A pull request already exists for acme:x.' });
    repo.prs.openNewPr('x', 'main', 'origin');
    const title = await screen.findByDisplayValue('One');
    await fireEvent.input(title, { target: { value: 'My title' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Open pull request' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('already exists');
    expect(screen.getByDisplayValue('My title')).toBeInTheDocument();
    expect(repo.prs.newPr).not.toBeNull();
  });

  it('calls it a merge request on GitLab', async () => {
    const { repo } = setup([commit('One')], [branch('x', false), branch('origin/x', true)]);
    repo.remotes = [{ name: 'origin', url: 'https://gitlab.com/acme/app.git' }] as never;
    repo.prs.openNewPr('x', 'main', 'origin');
    expect(await screen.findByRole('button', { name: 'Open merge request' })).toBeInTheDocument();
  });
});

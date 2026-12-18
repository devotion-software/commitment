/**
 * Publish to GitHub…: makes the repository on a linked GitHub account, adds
 * it as origin and pushes the branch; with no GitHub account, says to link one.
 */
import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import type { Account, RepoStatus } from '$lib/types';

const accounts: Account[] = [];
vi.mock('$lib/commands/credentials', () => ({
  listAccounts: vi.fn(async () => accounts),
}));
vi.mock('$lib/commands/forge', async (orig) => ({
  ...(await orig<typeof import('$lib/commands/forge')>()),
  createForgeRepo: vi.fn(async () => ({
    owner: 'me',
    name: 'shop-app',
    fullName: 'me/shop-app',
    description: null,
    private: true,
    httpsUrl: 'https://github.com/me/shop-app.git',
    sshUrl: 'git@github.com:me/shop-app.git',
    webUrl: 'https://github.com/me/shop-app',
    updatedAt: null,
  })),
}));

import PublishRepoDialog from '$lib/components/PublishRepoDialog.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';
import * as forge from '$lib/commands/forge';

const account = (id: string, provider: Account['provider']): Account => ({
  id,
  provider,
  host: provider === 'github' ? 'github.com' : 'gitlab.com',
  username: 'me',
  displayName: null,
  email: null,
  authType: 'oauth' as Account['authType'],
  createdAt: 0,
});

function repoHere() {
  const repo = new RepoStore('/code/shop app');
  repo.status = { branch: 'main' } as unknown as RepoStatus;
  const addRemote = vi.spyOn(repo, 'addRemote').mockResolvedValue();
  const push = vi.spyOn(repo, 'push').mockResolvedValue();
  return { repo, addRemote, push };
}

describe('Publish to GitHub', () => {
  it('makes the repository, adds it as origin and pushes', async () => {
    accounts.splice(0, accounts.length, account('gl', 'gitlab'), account('gh', 'github'));
    const { repo, addRemote, push } = repoHere();
    render(PublishRepoDialog, { props: { repo, open: true } });
    const name = await screen.findByRole('textbox', { name: 'Name' });
    // The folder's name, made one GitHub takes.
    expect(name).toHaveValue('shop-app');
    await fireEvent.click(screen.getByRole('button', { name: 'Publish' }));
    await waitFor(() => expect(push).toHaveBeenCalledWith('origin'));
    expect(forge.createForgeRepo).toHaveBeenCalledWith({
      accountId: 'gh',
      name: 'shop-app',
      private: true,
      description: null,
    });
    expect(addRemote).toHaveBeenCalledWith('origin', 'https://github.com/me/shop-app.git');
  });

  it('refuses a name GitHub would, and with no GitHub account says to link one', async () => {
    accounts.splice(0, accounts.length, account('gh', 'github'));
    const { repo } = repoHere();
    const first = render(PublishRepoDialog, { props: { repo, open: true } });
    const name = await screen.findByRole('textbox', { name: 'Name' });
    await fireEvent.input(name, { target: { value: 'my app' } });
    expect(screen.getByRole('alert')).toHaveTextContent(/letters, numbers/);
    expect(screen.getByRole('button', { name: 'Publish' })).toBeDisabled();
    first.unmount();

    accounts.splice(0, accounts.length, account('gl', 'gitlab'));
    const onManageAccounts = vi.fn();
    render(PublishRepoDialog, { props: { repo, open: true, onManageAccounts } });
    await fireEvent.click(await screen.findByRole('button', { name: 'Link account…' }));
    expect(onManageAccounts).toHaveBeenCalled();
  });
});

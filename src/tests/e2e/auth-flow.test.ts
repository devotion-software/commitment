/**
 * End-to-end UI test for the account-linking (auth) flow, driving the real
 * AccountsDialog component with mocked IPC.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import type { Account } from '$lib/types';

vi.mock('$lib/commands/credentials', () => ({
  listAccounts: vi.fn().mockResolvedValue([]),
  listSshKeys: vi.fn().mockResolvedValue([]),
  linkAccount: vi.fn(),
  unlinkAccount: vi.fn().mockResolvedValue(undefined),
  generateSshKey: vi.fn(),
  uploadSshKeyToForge: vi.fn(),
  oauthDeviceFlowStart: vi.fn(),
  oauthDeviceFlowPoll: vi.fn(),
  fetchAccountIdentity: vi.fn(),
}));

import * as cred from '$lib/commands/credentials';
import AccountsDialog from '$lib/components/AccountsDialog.svelte';
import { __resetAccountsStore } from '$lib/stores/accounts.svelte';

const mocked = vi.mocked(cred);

function account(id: string): Account {
  return {
    id,
    provider: 'github',
    host: 'github.com',
    username: 'octocat',
    displayName: null,
    email: null,
    authType: 'pat',
    createdAt: 0,
  };
}

describe('E2E: linking an account via personal access token', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    __resetAccountsStore();
  });

  it('links a GitHub account with a PAT and shows it', async () => {
    mocked.linkAccount.mockResolvedValue(account('a1'));
    // After linking, the reload returns the new account.
    mocked.listAccounts.mockResolvedValueOnce([]).mockResolvedValue([account('a1')]);

    render(AccountsDialog, { props: { open: true } });

    // Reveal the add-account form.
    await fireEvent.click(screen.getByText('Add account (personal access token)'));

    // Fill username + token (host defaults to github.com).
    const username = document.getElementById('acc-username') as HTMLInputElement;
    const token = document.getElementById('acc-token') as HTMLInputElement;
    await fireEvent.input(username, { target: { value: 'octocat' } });
    await fireEvent.input(token, { target: { value: 'ghp_secrettoken' } });

    await fireEvent.click(screen.getByRole('button', { name: 'Link account' }));

    await waitFor(() =>
      expect(mocked.linkAccount).toHaveBeenCalledWith(
        expect.objectContaining({
          provider: 'github',
          host: 'github.com',
          username: 'octocat',
          authType: 'pat',
          token: 'ghp_secrettoken',
        }),
      ),
    );
    // The newly-linked account appears in the list.
    await waitFor(() => expect(screen.getByText('octocat')).toBeInTheDocument());
  });

  it('validates that host, username and token are required', async () => {
    render(AccountsDialog, { props: { open: true } });
    await fireEvent.click(screen.getByText('Add account (personal access token)'));
    // Click Link with empty username/token.
    await fireEvent.click(screen.getByRole('button', { name: 'Link account' }));
    expect(await screen.findByText(/are required/i)).toBeInTheDocument();
    expect(mocked.linkAccount).not.toHaveBeenCalled();
  });

  it('unlinks an existing account', async () => {
    mocked.listAccounts.mockResolvedValue([account('a1')]);
    render(AccountsDialog, { props: { open: true } });

    await waitFor(() => expect(screen.getByText('octocat')).toBeInTheDocument());
    await fireEvent.click(screen.getByRole('button', { name: 'Unlink' }));
    expect(mocked.unlinkAccount).toHaveBeenCalledWith('a1');
  });
});

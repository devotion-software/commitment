/**
 * End-to-end UI test for the account-linking (auth) flow, driving the real
 * AccountsDialog component with mocked IPC.
 */
import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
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
  oauthDeviceFlowEnd: vi.fn().mockResolvedValue(undefined),
  reauthorizeAccount: vi.fn().mockResolvedValue(undefined),
}));

import * as cred from '$lib/commands/credentials';
import AccountsDialog from '$lib/components/AccountsDialog.svelte';
import { __resetAccountsStore, OAUTH_CLIENT_IDS } from '$lib/stores/accounts.svelte';
import { useToast } from '$lib/stores/toast.svelte';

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

  it('a Bitbucket API token is linked with the Atlassian email, for Basic auth', async () => {
    mocked.linkAccount.mockResolvedValue(account('b1'));
    render(AccountsDialog, { props: { open: true } });
    await fireEvent.click(screen.getByText('Add account (personal access token)'));
    const provider = screen.getByRole('combobox', { name: 'Provider' });
    await fireEvent.click(provider);
    await fireEvent.mouseDown(screen.getByRole('option', { name: 'Bitbucket' }));
    expect(screen.getByRole('combobox', { name: 'Token type' })).toBeInTheDocument();
    const field = (id: string) => document.getElementById(id) as HTMLInputElement;
    await fireEvent.input(field('acc-username'), { target: { value: 'jdoe' } });
    await fireEvent.input(field('acc-token'), { target: { value: 'ATATT3x' } });
    // The email is needed for an API token.
    await fireEvent.click(screen.getByRole('button', { name: 'Link account' }));
    expect(await screen.findByText(/signs in with your Atlassian email/)).toBeInTheDocument();
    expect(mocked.linkAccount).not.toHaveBeenCalled();
    await fireEvent.input(field('acc-email'), { target: { value: 'me@example.com' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Link account' }));
    await waitFor(() =>
      expect(mocked.linkAccount).toHaveBeenCalledWith(
        expect.objectContaining({
          provider: 'bitbucket',
          username: 'jdoe',
          token: 'ATATT3x',
          basicUser: 'me@example.com',
        }),
      ),
    );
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
    await fireEvent.click(screen.getByRole('button', { name: 'Remove' }));
    expect(mocked.unlinkAccount).toHaveBeenCalledWith('a1');
  });
});

describe('E2E: signing in via OAuth', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    __resetAccountsStore();
    // Clear any lingering toasts from a previous test.
    useToast()
      .toasts.slice()
      .forEach((t) => useToast().dismiss(t.id));
  });

  afterEach(() => {
    delete OAUTH_CLIENT_IDS.github;
  });

  it('completes the device flow and shows a success toast', async () => {
    OAUTH_CLIENT_IDS.github = 'test-client-id';
    mocked.oauthDeviceFlowStart.mockResolvedValue({
      flowId: 'flow-1',
      userCode: 'WXYZ-1234',
      verificationUri: 'https://github.com/login/device',
      verificationUriComplete: null,
      expiresIn: 900,
      interval: 5,
    });
    // First poll authorizes immediately (so no real sleep elapses).
    mocked.oauthDeviceFlowPoll.mockResolvedValue({ status: 'authorized' });
    mocked.fetchAccountIdentity.mockResolvedValue({
      username: 'octocat',
      displayName: 'The Octocat',
      email: null,
    });
    mocked.linkAccount.mockResolvedValue(account('a1'));
    mocked.listAccounts.mockResolvedValueOnce([]).mockResolvedValue([account('a1')]);

    render(AccountsDialog, { props: { open: true } });

    await fireEvent.click(screen.getByRole('button', { name: /Sign in with GitHub/i }));

    // A success toast naming the signed-in user appears.
    await waitFor(() =>
      expect(useToast().toasts.some((t) => t.type === 'success' && /octocat/.test(t.message))).toBe(
        true,
      ),
    );
    expect(mocked.linkAccount).toHaveBeenCalledWith(
      expect.objectContaining({ authType: 'oauth', username: 'octocat' }),
    );
  });
});

describe('E2E: removing or re-signing an OAuth account', () => {
  const gitlab: Account = {
    ...account('g1'),
    provider: 'gitlab',
    host: 'gitlab.example.com',
    username: 'jdoe',
    authType: 'oauth',
  };

  beforeEach(async () => {
    vi.clearAllMocks();
    __resetAccountsStore();
    const invoke = vi.mocked((await import('@tauri-apps/api/core')).invoke);
    invoke.mockImplementation(async (cmd: string) =>
      cmd === 'get_setting' ? JSON.stringify({ 'gitlab.example.com': 'app-id' }) : undefined,
    );
    mocked.listAccounts.mockResolvedValue([gitlab]);
  });

  it('Sign in again puts the new sign-in on the same account', async () => {
    mocked.oauthDeviceFlowStart.mockResolvedValue({
      flowId: 'flow-1',
      userCode: 'AAAA-1111',
      verificationUri: 'https://gitlab.example.com/oauth/device',
      verificationUriComplete: null,
      expiresIn: 900,
      interval: 5,
    });
    mocked.oauthDeviceFlowPoll.mockResolvedValue({ status: 'authorized' });
    mocked.fetchAccountIdentity.mockResolvedValue({
      username: 'jdoe',
      displayName: null,
      email: null,
    });
    render(AccountsDialog, { props: { open: true } });
    await fireEvent.click(await screen.findByRole('button', { name: 'Sign in again' }));
    await waitFor(() =>
      // By the flow's id: the new token stays in Rust.
      expect(mocked.reauthorizeAccount).toHaveBeenCalledWith({ id: 'g1', flowId: 'flow-1' }),
    );
    expect(mocked.oauthDeviceFlowStart).toHaveBeenCalledWith(
      expect.objectContaining({ provider: 'gitlab', clientId: 'app-id' }),
    );
    expect(mocked.linkAccount).not.toHaveBeenCalled();
    expect(mocked.unlinkAccount).not.toHaveBeenCalled();
  });

  it('Remove keeps the OAuth app and leaves sign-in set to that host', async () => {
    render(AccountsDialog, { props: { open: true } });
    const remove = await screen.findByRole('button', { name: 'Remove' });
    expect(remove.title).toMatch(/OAuth app for gitlab.example.com is kept/);
    mocked.listAccounts.mockResolvedValue([]);
    await fireEvent.click(remove);
    expect(mocked.unlinkAccount).toHaveBeenCalledWith('g1');
    await waitFor(() =>
      expect(screen.getByRole('button', { name: 'Sign in with GitLab' })).toBeEnabled(),
    );
    expect(screen.getByLabelText('OAuth host')).toHaveValue('gitlab.example.com');
    expect(screen.getByText('app-id')).toBeInTheDocument();
  });
});

describe('E2E: managing self-hosted OAuth client IDs', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    __resetAccountsStore();
  });

  it('lists, edits and deletes a saved client ID', async () => {
    const invoke = vi.mocked((await import('@tauri-apps/api/core')).invoke);
    // Backend returns one saved self-hosted client ID on load.
    invoke.mockImplementation(async (cmd: string) => {
      if (cmd === 'get_setting') return JSON.stringify({ 'ghe.corp.com': 'old-id' });
      if (cmd === 'set_setting') return undefined;
      return undefined;
    });

    render(AccountsDialog, { props: { open: true } });

    // The saved entry is listed.
    await waitFor(() => expect(screen.getByText('ghe.corp.com')).toBeInTheDocument());
    expect(screen.getByText('old-id')).toBeInTheDocument();

    // Edit → change the value → save persists via set_setting.
    await fireEvent.click(screen.getByRole('button', { name: 'Edit' }));
    const editInput = screen.getByLabelText('Client ID for ghe.corp.com') as HTMLInputElement;
    await fireEvent.input(editInput, { target: { value: 'new-id' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith(
        'set_setting',
        expect.objectContaining({
          key: 'oauth_client_ids',
          value: JSON.stringify({ 'ghe.corp.com': 'new-id' }),
        }),
      ),
    );

    // Delete → persists an empty map and removes the row.
    await fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
    await waitFor(() =>
      expect(invoke).toHaveBeenCalledWith(
        'set_setting',
        expect.objectContaining({ key: 'oauth_client_ids', value: JSON.stringify({}) }),
      ),
    );
    await waitFor(() => expect(screen.queryByText('ghe.corp.com')).not.toBeInTheDocument());
  });
});

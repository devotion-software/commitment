import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import type { Account, PollResult } from '$lib/types';

vi.mock('$lib/commands/credentials', () => ({
  listAccounts: vi.fn(),
  listSshKeys: vi.fn(),
  linkAccount: vi.fn(),
  unlinkAccount: vi.fn(),
  generateSshKey: vi.fn(),
  uploadSshKeyToForge: vi.fn(),
  oauthDeviceFlowStart: vi.fn(),
  oauthDeviceFlowPoll: vi.fn(),
  fetchAccountIdentity: vi.fn(),
}));

import * as cred from '$lib/commands/credentials';
import {
  AccountsStore,
  clientIdFor,
  oauthAvailable,
  OAUTH_CLIENT_IDS,
  pollUntilDone,
  scopeFor,
  useAccounts,
  __resetAccountsStore,
} from './accounts.svelte';

const mocked = vi.mocked(cred);

function account(id: string): Account {
  return {
    id,
    provider: 'github',
    host: 'github.com',
    username: 'me',
    displayName: null,
    email: null,
    authType: 'pat',
    createdAt: 0,
  };
}

describe('AccountsStore', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    __resetAccountsStore();
    mocked.listAccounts.mockResolvedValue([]);
    mocked.listSshKeys.mockResolvedValue([]);
  });

  it('load populates accounts and keys', async () => {
    mocked.listAccounts.mockResolvedValue([account('a')]);
    const store = new AccountsStore();
    await store.load();
    expect(store.accounts).toHaveLength(1);
    expect(store.error).toBeNull();
  });

  it('linkWithToken links as PAT and reloads', async () => {
    mocked.linkAccount.mockResolvedValue(account('a'));
    const store = new AccountsStore();
    await store.linkWithToken({
      provider: 'github',
      host: 'github.com',
      username: 'me',
      displayName: null,
      email: null,
      token: 'ghp_x',
    });
    expect(mocked.linkAccount).toHaveBeenCalledWith(
      expect.objectContaining({ authType: 'pat', token: 'ghp_x' }),
    );
    expect(mocked.listAccounts).toHaveBeenCalled();
  });

  it('records an error and rethrows when linking fails', async () => {
    mocked.linkAccount.mockRejectedValue({ message: 'bad token' });
    const store = new AccountsStore();
    await expect(
      store.linkWithToken({
        provider: 'github',
        host: 'github.com',
        username: 'me',
        displayName: null,
        email: null,
        token: 'x',
      }),
    ).rejects.toBeTruthy();
    expect(store.error).toBe('bad token');
  });

  it('useAccounts returns a singleton', () => {
    expect(useAccounts()).toBe(useAccounts());
  });
});

describe('AccountsStore.linkWithOAuth', () => {
  const noSleep = () => Promise.resolve();

  beforeEach(() => {
    vi.clearAllMocks();
    __resetAccountsStore();
    mocked.listAccounts.mockResolvedValue([]);
    mocked.listSshKeys.mockResolvedValue([]);
  });

  afterEach(() => {
    delete OAUTH_CLIENT_IDS.github;
  });

  it('runs start → poll → fetch-identity → link and reloads', async () => {
    OAUTH_CLIENT_IDS.github = 'test-client-id';
    mocked.oauthDeviceFlowStart.mockResolvedValue({
      deviceCode: 'dev',
      userCode: 'WXYZ-1234',
      verificationUri: 'https://github.com/login/device',
      verificationUriComplete: 'https://github.com/login/device?user_code=WXYZ-1234',
      expiresIn: 900,
      interval: 5,
    });
    mocked.oauthDeviceFlowPoll.mockResolvedValue({
      status: 'authorized',
      accessToken: 'gho_tok',
      refreshToken: null,
    });
    mocked.fetchAccountIdentity.mockResolvedValue({
      username: 'octocat',
      displayName: 'The Octocat',
      email: 'octo@github.com',
    });
    mocked.linkAccount.mockResolvedValue(account('a1'));

    const store = new AccountsStore();
    const opened: string[] = [];
    const linked = await store.linkWithOAuth(
      { provider: 'github', host: 'github.com', baseUrl: null },
      { sleep: noSleep, openUrl: (u) => opened.push(u) },
    );

    // Resolves to the linked account so callers can confirm success.
    expect(linked?.id).toBe('a1');
    // The verification page (complete form) is opened for the user.
    expect(opened).toEqual(['https://github.com/login/device?user_code=WXYZ-1234']);
    // Identity is fetched with the obtained token, then the account is linked as OAuth.
    expect(mocked.fetchAccountIdentity).toHaveBeenCalledWith({
      provider: 'github',
      host: 'github.com',
      token: 'gho_tok',
    });
    expect(mocked.linkAccount).toHaveBeenCalledWith(
      expect.objectContaining({
        provider: 'github',
        host: 'github.com',
        username: 'octocat',
        email: 'octo@github.com',
        authType: 'oauth',
        token: 'gho_tok',
      }),
    );
    expect(mocked.listAccounts).toHaveBeenCalled();
    // Device-flow state is cleared once done.
    expect(store.deviceFlow).toBeNull();
    expect(store.busy).toBe(false);
  });

  it('throws with a clear error when no client ID is configured', async () => {
    // A self-hosted host never inherits the build-time default, so this holds
    // regardless of whether VITE_*_OAUTH_CLIENT_ID is set in the environment.
    const store = new AccountsStore();
    await expect(
      store.linkWithOAuth(
        { provider: 'github', host: 'ghe.corp.com', baseUrl: 'https://ghe.corp.com' },
        { sleep: noSleep },
      ),
    ).rejects.toThrow(/client ID/i);
    expect(mocked.oauthDeviceFlowStart).not.toHaveBeenCalled();
  });

  it('surfaces a poll failure and clears device-flow state', async () => {
    OAUTH_CLIENT_IDS.github = 'test-client-id';
    mocked.oauthDeviceFlowStart.mockResolvedValue({
      deviceCode: 'dev',
      userCode: 'WXYZ-1234',
      verificationUri: 'https://github.com/login/device',
      verificationUriComplete: null,
      expiresIn: 900,
      interval: 5,
    });
    mocked.oauthDeviceFlowPoll.mockResolvedValue({ status: 'failed', message: 'access_denied' });

    const store = new AccountsStore();
    await expect(
      store.linkWithOAuth(
        { provider: 'github', host: 'github.com', baseUrl: null },
        { sleep: noSleep },
      ),
    ).rejects.toThrow('access_denied');
    expect(store.error).toBe('access_denied');
    expect(store.deviceFlow).toBeNull();
    expect(mocked.linkAccount).not.toHaveBeenCalled();
  });
});

describe('oauthAvailable / clientIdFor', () => {
  afterEach(() => {
    delete OAUTH_CLIENT_IDS.github;
    delete OAUTH_CLIENT_IDS.bitbucket;
  });

  it('is false for a provider without device-flow support', () => {
    // Bitbucket has no device flow even if an ID were somehow present.
    OAUTH_CLIENT_IDS.bitbucket = 'cid';
    expect(oauthAvailable('bitbucket')).toBe(false);
  });

  it('reflects the hard-coded client ID override', () => {
    OAUTH_CLIENT_IDS.github = 'cid';
    expect(clientIdFor('github')).toBe('cid');
    expect(oauthAvailable('github')).toBe(true);
  });
});

describe('per-host OAuth client IDs (self-hosted)', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    __resetAccountsStore();
    mocked.listAccounts.mockResolvedValue([]);
    mocked.listSshKeys.mockResolvedValue([]);
  });

  afterEach(() => {
    delete OAUTH_CLIENT_IDS.github;
  });

  it('resolves the build-time default only for the canonical host', () => {
    OAUTH_CLIENT_IDS.github = 'saas-id';
    const store = new AccountsStore();
    expect(store.resolveClientId('github', 'github.com')).toBe('saas-id');
    // A self-hosted GHE host does not inherit the SaaS client ID.
    expect(store.resolveClientId('github', 'ghe.corp.com')).toBe('');
    expect(store.canSignIn('github', 'ghe.corp.com')).toBe(false);
  });

  it('a saved per-host ID enables sign-in and overrides the default', () => {
    OAUTH_CLIENT_IDS.github = 'saas-id';
    const store = new AccountsStore();
    store.oauthClientIds = { 'ghe.corp.com': 'ghe-id', 'github.com': 'override-id' };
    expect(store.resolveClientId('github', 'ghe.corp.com')).toBe('ghe-id');
    expect(store.canSignIn('github', 'ghe.corp.com')).toBe(true);
    // Per-host value wins even for the canonical host.
    expect(store.resolveClientId('github', 'github.com')).toBe('override-id');
  });

  it('setOauthClientId updates state (and clears when emptied)', async () => {
    const store = new AccountsStore();
    await store.setOauthClientId('gitlab.example.com', ' selfhosted-id ');
    expect(store.oauthClientIds['gitlab.example.com']).toBe('selfhosted-id');
    expect(store.canSignIn('gitlab', 'gitlab.example.com')).toBe(true);
    await store.setOauthClientId('gitlab.example.com', '');
    expect(store.oauthClientIds['gitlab.example.com']).toBeUndefined();
  });

  it('linkWithOAuth uses the per-host client ID and base URL for self-hosted', async () => {
    const store = new AccountsStore();
    store.oauthClientIds = { 'gitlab.example.com': 'selfhosted-id' };
    mocked.oauthDeviceFlowStart.mockResolvedValue({
      deviceCode: 'dev',
      userCode: 'AAAA-1111',
      verificationUri: 'https://gitlab.example.com/-/device',
      verificationUriComplete: null,
      expiresIn: 900,
      interval: 5,
    });
    mocked.oauthDeviceFlowPoll.mockResolvedValue({
      status: 'authorized',
      accessToken: 'gl-oauth',
      refreshToken: 'gl-refresh',
      expiresIn: 7200,
    });
    mocked.fetchAccountIdentity.mockResolvedValue({
      username: 'jdoe',
      displayName: 'Jane Doe',
      email: null,
    });
    mocked.linkAccount.mockResolvedValue(account('a1'));

    await store.linkWithOAuth(
      { provider: 'gitlab', host: 'gitlab.example.com', baseUrl: 'https://gitlab.example.com' },
      { sleep: () => Promise.resolve() },
    );

    expect(mocked.oauthDeviceFlowStart).toHaveBeenCalledWith(
      expect.objectContaining({
        provider: 'gitlab',
        baseUrl: 'https://gitlab.example.com',
        clientId: 'selfhosted-id',
      }),
    );
    expect(mocked.linkAccount).toHaveBeenCalledWith(
      expect.objectContaining({ host: 'gitlab.example.com', username: 'jdoe', authType: 'oauth' }),
    );
    // GitLab's token expires: what renewing it takes is kept with the account.
    expect(mocked.linkAccount).toHaveBeenCalledWith(
      expect.objectContaining({
        token: 'gl-oauth',
        refreshToken: 'gl-refresh',
        expiresIn: 7200,
        clientId: 'selfhosted-id',
        baseUrl: 'https://gitlab.example.com',
      }),
    );
  });
});

describe('pollUntilDone', () => {
  const noSleep = () => Promise.resolve();

  it('returns tokens when authorized', async () => {
    const results: PollResult[] = [
      { status: 'pending' },
      { status: 'authorized', accessToken: 'tok', refreshToken: 'ref', expiresIn: 7200 },
    ];
    let i = 0;
    const poll = vi.fn(() => Promise.resolve(results[i++]));
    const out = await pollUntilDone(poll, 1, { sleep: noSleep });
    expect(out).toEqual({ accessToken: 'tok', refreshToken: 'ref', expiresIn: 7200 });
    expect(poll).toHaveBeenCalledTimes(2);
  });

  it('throws on failure', async () => {
    const poll = vi.fn(() => Promise.resolve<PollResult>({ status: 'failed', message: 'denied' }));
    await expect(pollUntilDone(poll, 1, { sleep: noSleep })).rejects.toThrow('denied');
  });

  it('backs off on slowDown then succeeds', async () => {
    const results: PollResult[] = [
      { status: 'slowDown' },
      { status: 'authorized', accessToken: 't', refreshToken: null },
    ];
    let i = 0;
    const sleeps: number[] = [];
    const poll = vi.fn(() => Promise.resolve(results[i++]));
    await pollUntilDone(poll, 5, {
      sleep: (ms) => {
        sleeps.push(ms);
        return Promise.resolve();
      },
    });
    // After slowDown the interval grows 5 → 10 seconds.
    expect(sleeps[0]).toBe(10000);
  });

  it('times out after maxAttempts', async () => {
    const poll = vi.fn(() => Promise.resolve<PollResult>({ status: 'pending' }));
    await expect(pollUntilDone(poll, 1, { sleep: noSleep, maxAttempts: 3 })).rejects.toThrow(
      'timed out',
    );
    expect(poll).toHaveBeenCalledTimes(3);
  });
});

describe('scopeFor', () => {
  it('returns provider scopes', () => {
    expect(scopeFor('github')).toContain('repo');
    expect(scopeFor('gitlab')).toContain('api');
    expect(scopeFor('bitbucket')).toBe('');
  });
});

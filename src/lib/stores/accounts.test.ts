import { describe, it, expect, vi, beforeEach } from 'vitest';
import type { Account, PollResult } from '$lib/types';

vi.mock('$lib/commands/credentials', () => ({
  listAccounts: vi.fn(),
  listSshKeys: vi.fn(),
  linkAccount: vi.fn(),
  unlinkAccount: vi.fn(),
  generateSshKey: vi.fn(),
  uploadSshKeyToForge: vi.fn(),
}));

import * as cred from '$lib/commands/credentials';
import {
  AccountsStore,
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
        token: 'x',
      }),
    ).rejects.toBeTruthy();
    expect(store.error).toBe('bad token');
  });

  it('useAccounts returns a singleton', () => {
    expect(useAccounts()).toBe(useAccounts());
  });
});

describe('pollUntilDone', () => {
  const noSleep = () => Promise.resolve();

  it('returns tokens when authorized', async () => {
    const results: PollResult[] = [
      { status: 'pending' },
      { status: 'authorized', accessToken: 'tok', refreshToken: 'ref' },
    ];
    let i = 0;
    const poll = vi.fn(() => Promise.resolve(results[i++]));
    const out = await pollUntilDone(poll, 1, { sleep: noSleep });
    expect(out).toEqual({ accessToken: 'tok', refreshToken: 'ref' });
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

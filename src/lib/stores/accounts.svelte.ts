import type { Account, DeviceCodeResponse, PollResult, Provider, SshKeyInfo } from '$lib/types';
import * as cred from '$lib/commands/credentials';

/** OAuth app client IDs, configured per provider (empty until the user/app
 *  supplies one; GitHub/GitLab device flow requires a registered OAuth app). */
export const OAUTH_CLIENT_IDS: Partial<Record<Provider, string>> = {
  // Populate at build time or via settings; empty → PAT fallback is used.
};

const OAUTH_SCOPES: Partial<Record<Provider, string>> = {
  github: 'repo read:user',
  gitlab: 'read_user api',
};

function errorMessage(e: unknown): string {
  if (e && typeof e === 'object' && 'message' in e)
    return String((e as { message: string }).message);
  return String(e);
}

/** App-wide linked-accounts + SSH-keys store. */
export class AccountsStore {
  accounts = $state<Account[]>([]);
  sshKeys = $state<SshKeyInfo[]>([]);
  loading = $state(false);
  error = $state<string | null>(null);

  // Active device-flow state, if any.
  deviceFlow = $state<DeviceCodeResponse | null>(null);
  deviceFlowProvider = $state<Provider | null>(null);

  async load(): Promise<void> {
    this.loading = true;
    this.error = null;
    try {
      const [accounts, sshKeys] = await Promise.all([cred.listAccounts(), cred.listSshKeys()]);
      this.accounts = accounts;
      this.sshKeys = sshKeys;
    } catch (e) {
      this.error = errorMessage(e);
    } finally {
      this.loading = false;
    }
  }

  /** True while a one-off mutation (link/generate) is in flight, so its button
   *  can be disabled to prevent a double-submit. */
  busy = $state(false);

  /** Link via personal access token (works for every provider/host). */
  async linkWithToken(input: {
    provider: Provider;
    host: string;
    username: string;
    displayName: string | null;
    token: string;
  }): Promise<void> {
    if (this.busy) return;
    this.busy = true;
    try {
      await cred.linkAccount({ ...input, authType: 'pat' });
      await this.load();
    } catch (e) {
      this.error = errorMessage(e);
      throw e;
    } finally {
      this.busy = false;
    }
  }

  /** Transient status message for one-off actions (unlink/upload) shown in the
   *  dialog; cleared when null. */
  notice = $state<string | null>(null);

  async unlink(id: string): Promise<void> {
    this.error = null;
    try {
      await cred.unlinkAccount(id);
      await this.load();
    } catch (e) {
      this.error = errorMessage(e);
    }
  }

  async generateSshKey(name: string, comment: string): Promise<SshKeyInfo> {
    this.busy = true;
    try {
      const key = await cred.generateSshKey(name, comment);
      await this.load();
      return key;
    } finally {
      this.busy = false;
    }
  }

  async uploadSshKey(accountId: string, title: string, publicKey: string): Promise<void> {
    this.error = null;
    this.notice = null;
    try {
      await cred.uploadSshKeyToForge(accountId, title, publicKey);
      this.notice = 'SSH key uploaded to the forge.';
    } catch (e) {
      this.error = errorMessage(e);
    }
  }
}

/**
 * Run an OAuth device-flow poll loop until it resolves, honouring the server's
 * interval and slow-down. `sleep` is injected so it's testable. Returns the
 * access/refresh tokens on success or throws on failure/timeout.
 */
export async function pollUntilDone(
  poll: () => Promise<PollResult>,
  intervalSeconds: number,
  opts: {
    sleep: (_ms: number) => Promise<void>;
    maxAttempts?: number;
  },
): Promise<{ accessToken: string; refreshToken: string | null }> {
  let interval = intervalSeconds;
  const maxAttempts = opts.maxAttempts ?? 180;
  for (let attempt = 0; attempt < maxAttempts; attempt += 1) {
    const result = await poll();
    switch (result.status) {
      case 'authorized':
        return { accessToken: result.accessToken, refreshToken: result.refreshToken };
      case 'failed':
        throw new Error(result.message);
      case 'slowDown':
        interval += 5;
        break;
      case 'pending':
        break;
    }
    await opts.sleep(interval * 1000);
  }
  throw new Error('device authorization timed out');
}

/** Resolve the configured OAuth scope for a provider. */
export function scopeFor(provider: Provider): string {
  return OAUTH_SCOPES[provider] ?? '';
}

let singleton: AccountsStore | null = null;
export function useAccounts(): AccountsStore {
  if (!singleton) singleton = new AccountsStore();
  return singleton;
}

export function __resetAccountsStore(): void {
  singleton = null;
}

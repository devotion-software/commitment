import type { Account, DeviceCodeResponse, PollResult, Provider, SshKeyInfo } from '$lib/types';
import * as cred from '$lib/commands/credentials';
import { getSetting, setSetting } from '$lib/commands/config';

/** OAuth app client IDs, configured per provider (empty until the user/app
 *  supplies one; GitHub/GitLab device flow requires a registered OAuth app).
 *  Values here override the build-time `VITE_*_OAUTH_CLIENT_ID` env vars. */
export const OAUTH_CLIENT_IDS: Partial<Record<Provider, string>> = {
  // Populate here to hard-code an ID; otherwise set VITE_GITHUB_OAUTH_CLIENT_ID
  // / VITE_GITLAB_OAUTH_CLIENT_ID at build time. Empty → PAT fallback is used.
};

const OAUTH_SCOPES: Partial<Record<Provider, string>> = {
  github: 'repo read:user',
  gitlab: 'read_user api',
};

/** Providers that support the OAuth device-authorization flow. */
export const OAUTH_PROVIDERS: Provider[] = ['github', 'gitlab'];

/** Canonical (SaaS) host per provider; the build-time client ID only applies to
 *  these. Self-hosted instances (GHE / self-managed GitLab) use a per-host ID. */
export const DEFAULT_HOSTS: Record<Provider, string> = {
  github: 'github.com',
  gitlab: 'gitlab.com',
  bitbucket: 'bitbucket.org',
  generic: '',
};

/** Settings key for the persisted per-host OAuth client-ID map (host → id). */
const OAUTH_CLIENT_IDS_KEY = 'oauth_client_ids';

function envClientId(provider: Provider): string | undefined {
  const env = import.meta.env as unknown as Record<string, string | undefined>;
  switch (provider) {
    case 'github':
      return env.VITE_GITHUB_OAUTH_CLIENT_ID;
    case 'gitlab':
      return env.VITE_GITLAB_OAUTH_CLIENT_ID;
    default:
      return undefined;
  }
}

/** Resolve the OAuth client ID for a provider (empty string if none configured). */
export function clientIdFor(provider: Provider): string {
  return (OAUTH_CLIENT_IDS[provider] ?? envClientId(provider) ?? '').trim();
}

/** Whether OAuth sign-in is available for a provider (supported + has a client ID). */
export function oauthAvailable(provider: Provider): boolean {
  return OAUTH_PROVIDERS.includes(provider) && clientIdFor(provider) !== '';
}

function errorMessage(e: unknown): string {
  if (e && typeof e === 'object' && 'message' in e)
    return String((e as { message: string }).message);
  return String(e);
}

/** Parse the persisted host→client-id map, tolerating absent/corrupt values. */
function parseClientIds(raw: string | null): Record<string, string> {
  if (!raw) return {};
  try {
    const parsed = JSON.parse(raw);
    return parsed && typeof parsed === 'object' ? (parsed as Record<string, string>) : {};
  } catch {
    return {};
  }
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

  /** User-supplied OAuth client IDs keyed by host, for self-hosted instances
   *  (GHE / self-managed GitLab) whose ID can't be baked in at build time. */
  oauthClientIds = $state<Record<string, string>>({});

  async load(): Promise<void> {
    this.loading = true;
    this.error = null;
    try {
      const [accounts, sshKeys, rawIds] = await Promise.all([
        cred.listAccounts(),
        cred.listSshKeys(),
        getSetting(OAUTH_CLIENT_IDS_KEY),
      ]);
      this.accounts = accounts ?? [];
      this.sshKeys = sshKeys ?? [];
      this.oauthClientIds = parseClientIds(rawIds);
    } catch (e) {
      this.error = errorMessage(e);
    } finally {
      this.loading = false;
    }
  }

  /** Resolve the OAuth client ID for a (provider, host): a saved per-host
   *  override wins (needed for self-hosted GHE/GitLab); otherwise the build-time
   *  default applies, but only for the provider's canonical SaaS host. */
  resolveClientId(provider: Provider, host: string): string {
    const perHost = this.oauthClientIds[host]?.trim();
    if (perHost) return perHost;
    if (host === DEFAULT_HOSTS[provider]) return clientIdFor(provider);
    return '';
  }

  /** Whether OAuth sign-in can proceed for this provider + host. */
  canSignIn(provider: Provider, host: string): boolean {
    return OAUTH_PROVIDERS.includes(provider) && this.resolveClientId(provider, host) !== '';
  }

  /** Save (or clear, when empty) the OAuth client ID for a host and persist it. */
  async setOauthClientId(host: string, clientId: string): Promise<void> {
    const h = host.trim();
    if (!h) return;
    const trimmed = clientId.trim();
    const next = { ...this.oauthClientIds };
    if (trimmed) next[h] = trimmed;
    else delete next[h];
    this.oauthClientIds = next;
    try {
      await setSetting(OAUTH_CLIENT_IDS_KEY, JSON.stringify(next));
    } catch (e) {
      this.error = errorMessage(e);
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
    email: string | null;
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

  /**
   * Link an account via the OAuth device-authorization flow: request a device
   * code, surface it (opening the verification page via `openUrl`), poll until
   * the user approves, then fetch their identity from the forge and link the
   * account with the obtained token. `sleep`/`openUrl` are injectable for tests.
   * Resolves to the linked account on success.
   */
  async linkWithOAuth(
    input: {
      provider: Provider;
      host: string;
      baseUrl: string | null;
      /** Sign this account in again: its token is replaced, the account kept
       *  (unless you sign in as someone else, which links a new account). */
      replace?: Account;
    },
    deps: {
      openUrl?: (_url: string) => void;
      sleep?: (_ms: number) => Promise<void>;
    } = {},
  ): Promise<Account | undefined> {
    if (this.busy) return undefined;
    const clientId = this.resolveClientId(input.provider, input.host);
    if (!clientId) {
      this.error = `No OAuth client ID configured for ${input.host}. Add one, or use a personal access token instead.`;
      throw new Error(this.error);
    }
    const openUrl = deps.openUrl ?? (() => {});
    const sleep = deps.sleep ?? ((ms: number) => new Promise<void>((r) => setTimeout(r, ms)));

    this.busy = true;
    this.error = null;
    try {
      const device = await cred.oauthDeviceFlowStart({
        provider: input.provider,
        baseUrl: input.baseUrl,
        clientId,
        scope: scopeFor(input.provider),
      });
      this.deviceFlow = device;
      this.deviceFlowProvider = input.provider;
      openUrl(device.verificationUriComplete ?? device.verificationUri);

      const { accessToken, refreshToken, expiresIn } = await pollUntilDone(
        () =>
          cred.oauthDeviceFlowPoll({
            provider: input.provider,
            baseUrl: input.baseUrl,
            clientId,
            deviceCode: device.deviceCode,
          }),
        device.interval,
        { sleep },
      );

      const identity = await cred.fetchAccountIdentity({
        provider: input.provider,
        host: input.host,
        token: accessToken,
      });
      const same = input.replace;
      if (same && same.username.toLowerCase() === identity.username.toLowerCase()) {
        await cred.reauthorizeAccount({
          id: same.id,
          token: accessToken,
          refreshToken,
          expiresIn,
          clientId,
          baseUrl: input.baseUrl,
        });
        await this.load();
        return same;
      }
      const account = await cred.linkAccount({
        provider: input.provider,
        host: input.host,
        username: identity.username,
        displayName: identity.displayName,
        email: identity.email,
        authType: 'oauth',
        token: accessToken,
        refreshToken,
        expiresIn,
        clientId,
        baseUrl: input.baseUrl,
      });
      await this.load();
      return account;
    } catch (e) {
      this.error = errorMessage(e);
      throw e;
    } finally {
      this.busy = false;
      this.deviceFlow = null;
      this.deviceFlowProvider = null;
    }
  }

  /** Transient status message for one-off actions (unlink/upload) shown in the
   *  dialog; cleared when null. */
  notice = $state<string | null>(null);

  /** Each account's organisations, once fetched; null when they couldn't be. */
  orgs = $state<Record<string, string[] | null>>({});

  /** Fetch an account's organisations (once). */
  async loadOrgs(id: string): Promise<void> {
    if (id in this.orgs) return;
    this.orgs[id] = null;
    try {
      this.orgs[id] = await cred.accountOrgs(id);
    } catch {
      this.orgs[id] = null;
    }
  }

  /** Set what kind of account this is ("Work", "Personal"). */
  async setLabel(id: string, label: string): Promise<void> {
    this.error = null;
    try {
      await cred.setAccountLabel(id, label);
      this.accounts = this.accounts.map((a) =>
        a.id === id ? { ...a, label: label.trim() || null } : a,
      );
    } catch (e) {
      this.error = errorMessage(e);
    }
  }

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
): Promise<{ accessToken: string; refreshToken: string | null; expiresIn: number | null }> {
  let interval = intervalSeconds;
  const maxAttempts = opts.maxAttempts ?? 180;
  for (let attempt = 0; attempt < maxAttempts; attempt += 1) {
    const result = await poll();
    switch (result.status) {
      case 'authorized':
        return {
          accessToken: result.accessToken,
          refreshToken: result.refreshToken,
          expiresIn: result.expiresIn ?? null,
        };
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

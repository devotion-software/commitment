import { invoke } from './invoke';
import type {
  Account,
  AuthType,
  DeviceFlowStarted,
  Identity,
  PollResult,
  Provider,
  SshKeyInfo,
} from '$lib/types';

// ── Accounts ──────────────────────────────────────────────────────────────────

export function listAccounts(): Promise<Account[]> {
  return invoke<Account[]>('list_accounts');
}

export function linkAccount(input: {
  provider: Provider;
  host: string;
  username: string;
  displayName: string | null;
  email: string | null;
  authType: AuthType;
  /** A personal access token you typed… */
  token?: string;
  /** Bitbucket API token / app password: who signs in with it (Atlassian
   *  email / username), sent as Basic auth. */
  basicUser?: string | null;
  /** …or an approved OAuth sign-in, whose token stays in Rust. */
  flowId?: string;
}): Promise<Account> {
  return invoke<Account>('link_account', input);
}

/** Put a fresh OAuth sign-in's token (by its flow) on an existing account. */
export function reauthorizeAccount(input: { id: string; flowId: string }): Promise<void> {
  return invoke('reauthorize_account', input);
}

export function setAccountLabel(id: string, label: string): Promise<void> {
  return invoke('set_account_label', { id, label });
}

/** Organisations / groups / workspaces the account belongs to (lowercase). */
export function accountOrgs(id: string): Promise<string[]> {
  return invoke<string[]>('account_orgs', { id });
}

export function unlinkAccount(id: string): Promise<void> {
  return invoke('unlink_account', { id });
}

export function resolveAccount(
  remoteUrl: string,
  preferredId: string | null = null,
): Promise<Account | null> {
  return invoke<Account | null>('resolve_account', { remoteUrl, preferredId });
}

export function setAccountToken(id: string, token: string): Promise<void> {
  return invoke('set_account_token', { id, token });
}

export function hasAccountToken(id: string): Promise<boolean> {
  return invoke<boolean>('has_account_token', { id });
}

// ── OAuth device flow ─────────────────────────────────────────────────────────

export function oauthDeviceFlowStart(input: {
  provider: Provider;
  baseUrl: string | null;
  clientId: string;
  scope: string;
}): Promise<DeviceFlowStarted> {
  return invoke<DeviceFlowStarted>('oauth_device_flow_start', input);
}

export function oauthDeviceFlowPoll(flowId: string): Promise<PollResult> {
  return invoke<PollResult>('oauth_device_flow_poll', { flowId });
}

/** Forget a device flow, and any token it earned that no account took. */
export function oauthDeviceFlowEnd(flowId: string): Promise<void> {
  return invoke('oauth_device_flow_end', { flowId });
}

/** Who signed in with an approved device flow (to fill in the account). */
export function fetchAccountIdentity(input: {
  provider: Provider;
  host: string;
  flowId: string;
}): Promise<Identity> {
  return invoke<Identity>('fetch_account_identity', input);
}

// ── SSH ───────────────────────────────────────────────────────────────────────

export function listSshKeys(): Promise<SshKeyInfo[]> {
  return invoke<SshKeyInfo[]>('list_ssh_keys');
}

export function generateSshKey(name: string, comment: string): Promise<SshKeyInfo> {
  return invoke<SshKeyInfo>('generate_ssh_key', { name, comment });
}

export function uploadSshKeyToForge(
  accountId: string,
  title: string,
  publicKey: string,
): Promise<void> {
  return invoke('upload_ssh_key_to_forge', { accountId, title, publicKey });
}

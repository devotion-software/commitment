import { invoke } from '@tauri-apps/api/core';
import type {
  Account,
  AuthType,
  DeviceCodeResponse,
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
  authType: AuthType;
  token: string;
}): Promise<Account> {
  return invoke<Account>('link_account', input);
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
}): Promise<DeviceCodeResponse> {
  return invoke<DeviceCodeResponse>('oauth_device_flow_start', input);
}

export function oauthDeviceFlowPoll(input: {
  provider: Provider;
  baseUrl: string | null;
  clientId: string;
  deviceCode: string;
}): Promise<PollResult> {
  return invoke<PollResult>('oauth_device_flow_poll', input);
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

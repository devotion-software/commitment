import { invoke } from '@tauri-apps/api/core';
import type { RuleInfo, SecretFinding } from '$lib/types';

export function listSecretRules(): Promise<RuleInfo[]> {
  return invoke<RuleInfo[]>('list_secret_rules');
}

export function getDisabledSecretRules(path: string): Promise<string[]> {
  return invoke<string[]>('get_disabled_secret_rules', { path });
}

export function setDisabledSecretRules(path: string, ruleIds: string[]): Promise<void> {
  return invoke('set_disabled_secret_rules', { path, ruleIds });
}

export function scanStagedSecrets(path: string): Promise<SecretFinding[]> {
  return invoke<SecretFinding[]>('scan_staged_secrets', { path });
}

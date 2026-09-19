<!--
  AccountsPanel — linked forge accounts + local SSH keys management. Rendered
  both standalone (AccountsDialog) and as the "Accounts" section of the settings
  page, so it carries no modal chrome of its own.
-->
<script lang="ts">
  import { open as openShell } from '@tauri-apps/plugin-shell';
  import type { Provider } from '$lib/types';
  import { useAccounts, oauthAvailable, OAUTH_PROVIDERS } from '$lib/stores/accounts.svelte';
  import Select from '$lib/components/ui/Select.svelte';
  import ErrorMessage from '$lib/components/ErrorMessage.svelte';

  const store = useAccounts();

  // OAuth sign-in form (device flow — GitHub/GitLab only).
  let oauthProvider = $state<Provider>('github');
  let oauthHost = $state('github.com');
  let oauthError = $state<string | null>(null);
  const canOAuth = $derived(oauthAvailable(oauthProvider));

  // New-account (PAT) form.
  let provider = $state<Provider>('github');
  let host = $state('github.com');
  let username = $state('');
  let email = $state('');
  let token = $state('');
  let linkError = $state<string | null>(null);

  // SSH key generation.
  let keyName = $state('id_ed25519_commitment');
  let keyComment = $state('');
  let genError = $state<string | null>(null);

  const providerHosts: Record<Provider, string> = {
    github: 'github.com',
    gitlab: 'gitlab.com',
    bitbucket: 'bitbucket.org',
    generic: '',
  };

  function onProviderChange() {
    host = providerHosts[provider];
  }

  function onOauthProviderChange() {
    oauthHost = providerHosts[oauthProvider];
  }

  /** GitHub.com / GitLab.com use the default endpoints (no base URL); any other
   *  host is treated as a self-hosted instance. */
  function oauthBaseUrl(): string | null {
    const h = oauthHost.trim();
    return h === providerHosts[oauthProvider] ? null : `https://${h}`;
  }

  async function signInOAuth() {
    oauthError = null;
    if (!oauthHost.trim()) {
      oauthError = 'Host is required.';
      return;
    }
    try {
      await store.linkWithOAuth(
        { provider: oauthProvider, host: oauthHost.trim(), baseUrl: oauthBaseUrl() },
        {
          openUrl: (url) => {
            // Best-effort; the code is still shown if the browser can't open.
            openShell(url).catch(() => {});
          },
        },
      );
    } catch (e) {
      oauthError = (e as { message?: string })?.message ?? String(e);
    }
  }

  async function link() {
    linkError = null;
    if (!host.trim() || !username.trim() || !token.trim()) {
      linkError = 'Host, username and token are required.';
      return;
    }
    try {
      await store.linkWithToken({
        provider,
        host: host.trim(),
        username: username.trim(),
        displayName: null,
        email: email.trim() || null,
        token: token.trim(),
      });
      username = '';
      email = '';
      token = '';
    } catch (e) {
      linkError = (e as { message?: string })?.message ?? String(e);
    }
  }

  async function generate() {
    genError = null;
    try {
      await store.generateSshKey(keyName.trim(), keyComment.trim());
    } catch (e) {
      genError = (e as { message?: string })?.message ?? String(e);
    }
  }

  async function copyKey(text: string) {
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      // Clipboard may be unavailable; ignore.
    }
  }

  /** Load accounts + keys. Callers invoke this when the panel becomes visible. */
  export function load() {
    store.load();
  }
</script>

<div class="accounts-panel">
  {#if store.error}
    <ErrorMessage message={store.error} />
  {/if}
  {#if store.notice}
    <div class="banner ok" role="status">{store.notice}</div>
  {/if}

  <!-- Linked accounts -->
  <section>
    <h3>Linked Accounts</h3>
    <ul class="accounts">
      {#each store.accounts as a (a.id)}
        <li class="account">
          <span class="acc-provider {a.provider}">{a.provider}</span>
          <span class="acc-main">
            <span class="acc-user">{a.username}</span>
            <span class="acc-host">{a.email ? `${a.email} · ${a.host}` : a.host}</span>
          </span>
          <span class="acc-auth">{a.authType}</span>
          <button class="mini danger" onclick={() => store.unlink(a.id)}>Unlink</button>
        </li>
      {:else}
        <li class="empty">No linked accounts</li>
      {/each}
    </ul>

    <!-- OAuth sign-in (device flow) -->
    <div class="oauth">
      {#if oauthError}<ErrorMessage message={oauthError} />{/if}
      {#if store.deviceFlow}
        <div class="device-flow" role="status">
          <p class="df-prompt">
            To finish signing in, enter this code at
            <a href={store.deviceFlow.verificationUri} target="_blank" rel="noreferrer"
              >{store.deviceFlow.verificationUri}</a
            >:
          </p>
          <div class="user-code mono">{store.deviceFlow.userCode}</div>
          <div class="df-actions">
            <button class="mini" onclick={() => copyKey(store.deviceFlow?.userCode ?? '')}
              >Copy code</button
            >
            <span class="df-waiting">Waiting for authorization…</span>
          </div>
        </div>
      {:else}
        <div class="oauth-row">
          <Select
            id="oauth-provider"
            aria-label="OAuth provider"
            size="sm"
            value={oauthProvider}
            onchange={(v) => {
              oauthProvider = v as Provider;
              onOauthProviderChange();
            }}
            options={OAUTH_PROVIDERS.map((p) => ({
              value: p,
              label: p === 'github' ? 'GitHub' : 'GitLab',
            }))}
          />
          <input
            id="oauth-host"
            class="field"
            bind:value={oauthHost}
            aria-label="OAuth host"
            placeholder="github.com"
          />
          <button
            class="primary"
            disabled={store.loading || store.busy || !canOAuth}
            onclick={signInOAuth}
            >Sign in with {oauthProvider === 'github' ? 'GitHub' : 'GitLab'}</button
          >
        </div>
        {#if !canOAuth}
          <p class="oauth-hint">
            No OAuth client ID configured for this provider — set
            <code>VITE_{oauthProvider.toUpperCase()}_OAUTH_CLIENT_ID</code> at build time, or use a personal
            access token below.
          </p>
        {/if}
      {/if}
    </div>

    <details class="add-account">
      <summary>Add account (personal access token)</summary>
      {#if linkError}<ErrorMessage message={linkError} />{/if}
      <div class="form-grid">
        <span class="grid-label">Provider</span>
        <Select
          id="acc-provider"
          aria-label="Provider"
          size="sm"
          value={provider}
          onchange={(v) => {
            provider = v as Provider;
            onProviderChange();
          }}
          options={[
            { value: 'github', label: 'GitHub' },
            { value: 'gitlab', label: 'GitLab' },
            { value: 'bitbucket', label: 'Bitbucket' },
            { value: 'generic', label: 'Generic' },
          ]}
          style="width:100%"
        />
        <label for="acc-host">Host</label>
        <input id="acc-host" class="field" bind:value={host} placeholder="github.com" />
        <label for="acc-username">Username</label>
        <input id="acc-username" class="field" bind:value={username} />
        <label for="acc-email">Email</label>
        <input
          id="acc-email"
          class="field"
          type="email"
          bind:value={email}
          placeholder="you@example.com"
        />
        <label for="acc-token">Token</label>
        <input id="acc-token" class="field" type="password" bind:value={token} />
      </div>
      <div class="form-actions">
        <button class="primary" disabled={store.loading || store.busy} onclick={link}
          >Link account</button
        >
      </div>
    </details>
  </section>

  <!-- SSH keys -->
  <section>
    <h3>SSH Keys</h3>
    <ul class="keys">
      {#each store.sshKeys as k (k.fingerprint)}
        <li class="key">
          <span class="key-main">
            <span class="key-algo">{k.algorithm}</span>
            <span class="key-fp mono">{k.fingerprint}</span>
            {#if k.comment}<span class="key-comment">{k.comment}</span>{/if}
          </span>
          <button class="mini" onclick={() => copyKey(k.publicKey)}>Copy public</button>
          {#if store.accounts.length > 0}
            <button
              class="mini"
              title="Upload to the first linked account"
              onclick={() =>
                store.uploadSshKey(store.accounts[0].id, k.comment || 'commitment', k.publicKey)}
              >Upload</button
            >
          {/if}
        </li>
      {:else}
        <li class="empty">No SSH keys found in ~/.ssh</li>
      {/each}
    </ul>

    <details class="gen-key">
      <summary>Generate a new ed25519 key</summary>
      {#if genError}<ErrorMessage message={genError} />{/if}
      <div class="form-grid">
        <label for="key-name">File name</label>
        <input id="key-name" class="field" bind:value={keyName} />
        <label for="key-comment">Comment</label>
        <input
          id="key-comment"
          class="field"
          bind:value={keyComment}
          placeholder="email@example.com"
        />
      </div>
      <div class="form-actions">
        <button class="primary" disabled={store.loading || store.busy} onclick={generate}
          >Generate</button
        >
      </div>
    </details>
  </section>
</div>

<style>
  .accounts-panel {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-6);
  }
  h3 {
    font-size: var(--font-size-md);
    margin-bottom: var(--spacing-2);
  }
  .accounts,
  .keys {
    list-style: none;
    margin-bottom: var(--spacing-3);
  }
  .account,
  .key {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: var(--spacing-1) 0;
    border-bottom: 1px solid var(--color-border);
  }
  .acc-provider {
    text-transform: capitalize;
    font-size: var(--font-size-xs);
    padding: 0 6px;
    border-radius: var(--radius-sm);
    background: var(--color-accent-subtle);
    color: var(--color-accent);
  }
  .acc-main,
  .key-main {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .acc-user {
    font-weight: var(--font-weight-medium);
    font-size: var(--font-size-sm);
  }
  .acc-host,
  .key-fp {
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .acc-auth {
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
  }
  .key-algo {
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
  }
  .key-comment {
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
  }
  .empty {
    padding: var(--spacing-2) 0;
    color: var(--color-text-disabled);
    font-size: var(--font-size-sm);
  }
  .oauth {
    margin-bottom: var(--spacing-3);
  }
  .oauth-row {
    display: flex;
    gap: var(--spacing-2);
    align-items: center;
  }
  .oauth-row .field {
    flex: 1;
    min-width: 0;
  }
  .oauth-hint {
    margin-top: var(--spacing-2);
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
  }
  .oauth-hint code {
    font-family: var(--font-family-mono);
    font-size: var(--font-size-xs);
  }
  .device-flow {
    padding: var(--spacing-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-bg-secondary, var(--color-bg-primary));
  }
  .df-prompt {
    font-size: var(--font-size-sm);
    margin-bottom: var(--spacing-2);
  }
  .df-prompt a {
    color: var(--color-accent);
  }
  .user-code {
    font-size: var(--font-size-xl);
    letter-spacing: 0.15em;
    font-weight: var(--font-weight-medium);
    text-align: center;
    padding: var(--spacing-2);
    background: var(--color-bg-primary);
    border-radius: var(--radius-sm);
    -webkit-user-select: text;
    user-select: text;
  }
  .df-actions {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    margin-top: var(--spacing-2);
  }
  .df-waiting {
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
  }
  details {
    margin-top: var(--spacing-2);
  }
  summary {
    cursor: pointer;
    font-size: var(--font-size-sm);
    color: var(--color-accent);
  }
  .form-grid {
    display: grid;
    grid-template-columns: 90px 1fr;
    gap: var(--spacing-2);
    align-items: center;
    margin: var(--spacing-2) 0;
  }
  .form-grid label,
  .form-grid .grid-label {
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .field {
    padding: var(--spacing-1) var(--spacing-2);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    font-size: var(--font-size-sm);
    -webkit-user-select: text;
    user-select: text;
  }
  .field:focus {
    outline: none;
    border-color: var(--color-accent);
  }
  .form-actions {
    display: flex;
    justify-content: flex-end;
  }
  .banner {
    padding: var(--spacing-2);
    border-radius: var(--radius-sm);
    font-size: var(--font-size-sm);
    margin-bottom: var(--spacing-3);
  }
  .banner.ok {
    background: var(--color-success-subtle);
    color: var(--color-success);
  }
  .primary {
    padding: var(--spacing-1) var(--spacing-4);
    background: var(--color-accent);
    color: var(--color-text-on-accent);
    border-radius: var(--radius-md);
    font-weight: var(--font-weight-medium);
  }
  .primary:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
  .mini {
    padding: var(--spacing-1) var(--spacing-2);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    font-size: var(--font-size-xs);
    color: var(--color-text-secondary);
  }
  .mini:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .mini.danger:hover {
    color: var(--color-danger);
    border-color: var(--color-danger);
  }
  .mono {
    font-family: var(--font-family-mono);
  }
</style>

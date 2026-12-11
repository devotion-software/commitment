<!--
  AccountsPanel — linked forge accounts + local SSH keys management. Rendered
  both standalone (AccountsDialog) and as the "Accounts" section of the settings
  page, so it carries no modal chrome of its own.
-->
<script lang="ts">
  import { open as openShell } from '@tauri-apps/plugin-shell';
  import type { Account, Provider } from '$lib/types';
  import { useAccounts, OAUTH_PROVIDERS, DEFAULT_HOSTS } from '$lib/stores/accounts.svelte';
  import { useToast } from '$lib/stores/toast.svelte';
  import Select from '$lib/components/ui/Select.svelte';
  import ErrorMessage from '$lib/components/ErrorMessage.svelte';

  const store = useAccounts();
  const toast = useToast();

  // OAuth sign-in form (device flow — GitHub/GitLab only).
  let oauthProvider = $state<Provider>('github');
  let oauthHost = $state('github.com');
  let oauthError = $state<string | null>(null);
  let clientIdInput = $state('');
  const canOAuth = $derived(store.canSignIn(oauthProvider, oauthHost.trim()));
  // Saved per-host client IDs, as [host, id] pairs sorted by host for display.
  const savedClientIds = $derived(
    Object.entries(store.oauthClientIds).sort(([a], [b]) => a.localeCompare(b)),
  );

  // Inline-edit state for the saved-client-IDs list.
  let editingHost = $state<string | null>(null);
  let editValue = $state('');
  // A host other than the provider's SaaS host is a self-hosted instance, whose
  // client ID can't be baked in at build time and must be supplied here.
  const isSelfHosted = $derived(oauthHost.trim() !== DEFAULT_HOSTS[oauthProvider]);

  // New-account (PAT) form.
  let provider = $state<Provider>('github');
  let host = $state('github.com');
  let username = $state('');
  let email = $state('');
  let token = $state('');
  /** Bitbucket: which kind of token, so it's sent the way Bitbucket wants. */
  let bbKind = $state<'api' | 'app' | 'access'>('api');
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
    syncClientIdInput();
  }

  /** Prefill the client-ID field with any saved value for the current host. */
  function syncClientIdInput() {
    clientIdInput = store.oauthClientIds[oauthHost.trim()] ?? '';
  }

  /** GitHub.com / GitLab.com use the default endpoints (no base URL); any other
   *  host is treated as a self-hosted instance. */
  function oauthBaseUrl(): string | null {
    const h = oauthHost.trim();
    return h === providerHosts[oauthProvider] ? null : `https://${h}`;
  }

  async function saveClientId() {
    oauthError = null;
    if (!oauthHost.trim()) {
      oauthError = 'Host is required.';
      return;
    }
    await store.setOauthClientId(oauthHost.trim(), clientIdInput.trim());
  }

  function startEdit(host: string) {
    editingHost = host;
    editValue = store.oauthClientIds[host] ?? '';
  }

  function cancelEdit() {
    editingHost = null;
    editValue = '';
  }

  async function saveEdit(host: string) {
    if (!editValue.trim()) return;
    await store.setOauthClientId(host, editValue.trim());
    // Keep the sign-in form's prefill in sync if it's the same host.
    if (oauthHost.trim() === host) syncClientIdInput();
    cancelEdit();
  }

  async function deleteClientId(host: string) {
    await store.setOauthClientId(host, '');
    if (editingHost === host) cancelEdit();
    if (oauthHost.trim() === host) syncClientIdInput();
  }

  async function signInOAuth() {
    oauthError = null;
    if (!oauthHost.trim()) {
      oauthError = 'Host is required.';
      return;
    }
    try {
      const account = await store.linkWithOAuth(
        { provider: oauthProvider, host: oauthHost.trim(), baseUrl: oauthBaseUrl() },
        {
          openUrl: (url) => {
            // Best-effort; the code is still shown if the browser can't open.
            openShell(url).catch(() => {});
          },
        },
      );
      if (account) {
        toast.addToast(`Signed in as ${account.username} on ${account.host}`, 'success');
      }
    } catch (e) {
      oauthError = (e as { message?: string })?.message ?? String(e);
    }
  }

  const baseUrlFor = (provider: Provider, host: string) =>
    host === providerHosts[provider] ? null : `https://${host}`;

  /** Sign an OAuth account in again: a fresh token on the same account. */
  async function signInAgain(a: Account) {
    oauthError = null;
    try {
      const account = await store.linkWithOAuth(
        { provider: a.provider, host: a.host, baseUrl: baseUrlFor(a.provider, a.host), replace: a },
        { openUrl: (url) => void openShell(url).catch(() => {}) },
      );
      if (account) {
        toast.addToast(`Signed in again as ${account.username} on ${account.host}`, 'success');
      }
    } catch (e) {
      oauthError = (e as { message?: string })?.message ?? String(e);
    }
  }

  /** Remove an account (and its token). Its host's OAuth app stays, and the
   *  sign-in form is left set to that host, ready to link it again. */
  async function remove(a: Account) {
    await store.unlink(a.id);
    if (store.error || a.authType !== 'oauth' || !store.canSignIn(a.provider, a.host)) return;
    oauthProvider = a.provider;
    oauthHost = a.host;
    syncClientIdInput();
    const forge = a.provider === 'github' ? 'GitHub' : 'GitLab';
    toast.addToast(
      `Removed ${a.username} on ${a.host}. Its OAuth app is kept: Sign in with ${forge} to link it again.`,
      'info',
    );
  }

  async function link() {
    linkError = null;
    if (!host.trim() || !username.trim() || !token.trim()) {
      linkError = 'Host, username and token are required.';
      return;
    }
    const bitbucket = provider === 'bitbucket';
    if (bitbucket && bbKind === 'api' && !email.trim()) {
      linkError = 'A Bitbucket API token signs in with your Atlassian email: add it.';
      return;
    }
    // API tokens sign in with the email, app passwords with the username;
    // access tokens on their own.
    const basicUser = !bitbucket
      ? null
      : bbKind === 'api'
        ? email.trim()
        : bbKind === 'app'
          ? username.trim()
          : null;
    try {
      await store.linkWithToken({
        provider,
        host: host.trim(),
        username: username.trim(),
        displayName: null,
        email: email.trim() || null,
        token: token.trim(),
        basicUser,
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
          <input
            class="acc-type"
            list="account-types"
            placeholder="Type"
            aria-label={`Type of account for ${a.username}`}
            title="What kind of account this is, shown when you commit (e.g. Work)"
            value={a.label ?? ''}
            onchange={(e) => store.setLabel(a.id, e.currentTarget.value)}
          />
          <span class="acc-auth">{a.authType}</span>
          {#if a.authType === 'oauth' && store.canSignIn(a.provider, a.host)}
            <button
              class="mini"
              disabled={store.busy}
              title="Sign in to {a.host} again and use the new sign-in for this account"
              onclick={() => signInAgain(a)}>Sign in again</button
            >
          {/if}
          <button
            class="mini danger"
            title={a.authType === 'oauth'
              ? `Remove this account and its sign-in from Commitment. The OAuth app for ${a.host} is kept, so you can sign in again.`
              : 'Remove this account and its token from Commitment'}
            onclick={() => remove(a)}>Remove</button
          >
        </li>
      {:else}
        <li class="empty">No linked accounts</li>
      {/each}
    </ul>
    <datalist id="account-types">
      <option value="Work"></option>
      <option value="Personal"></option>
      <option value="Open source"></option>
    </datalist>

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
            oninput={syncClientIdInput}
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
          <div class="oauth-clientid">
            <p class="oauth-hint">
              {#if isSelfHosted}
                Self-hosted <strong>{oauthHost.trim() || 'instance'}</strong> — register an OAuth application
                on it (device flow / non-confidential) and paste its client ID here.
              {:else}
                No OAuth client ID configured for {oauthHost.trim()}. Paste one below, or bake it in
                at build time via <code>VITE_{oauthProvider.toUpperCase()}_OAUTH_CLIENT_ID</code>.
              {/if}
            </p>
            <div class="oauth-row">
              <input
                id="oauth-clientid"
                class="field"
                bind:value={clientIdInput}
                aria-label="OAuth client ID"
                placeholder="Client ID / Application ID"
              />
              <button
                class="mini"
                disabled={!clientIdInput.trim() || !oauthHost.trim()}
                onclick={saveClientId}>Save client ID</button
              >
            </div>
          </div>
        {/if}
        {@render oauthHelp()}
      {/if}
    </div>

    <!-- Saved self-hosted OAuth client IDs -->
    {#if savedClientIds.length > 0}
      <div class="saved-clientids">
        <h4>Self-hosted OAuth apps</h4>
        <ul class="clientids">
          {#each savedClientIds as [host, id] (host)}
            <li class="clientid">
              {#if editingHost === host}
                <span class="ci-host mono">{host}</span>
                <input
                  class="field ci-edit"
                  bind:value={editValue}
                  aria-label={`Client ID for ${host}`}
                />
                <button class="mini" disabled={!editValue.trim()} onclick={() => saveEdit(host)}
                  >Save</button
                >
                <button class="mini" onclick={cancelEdit}>Cancel</button>
              {:else}
                <span class="ci-main">
                  <span class="ci-host">{host}</span>
                  <span class="ci-id mono">{id}</span>
                </span>
                <button class="mini" onclick={() => startEdit(host)}>Edit</button>
                <button class="mini danger" onclick={() => deleteClientId(host)}>Delete</button>
              {/if}
            </li>
          {/each}
        </ul>
      </div>
    {/if}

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
        {#if provider === 'bitbucket'}
          <span class="grid-label">Token type</span>
          <Select
            id="acc-bb-kind"
            aria-label="Token type"
            size="sm"
            value={bbKind}
            onchange={(v) => (bbKind = v as typeof bbKind)}
            options={[
              { value: 'api', label: 'API token (with your Atlassian email)' },
              { value: 'access', label: 'Access token (repository, project or workspace)' },
              { value: 'app', label: 'App password (deprecated)' },
            ]}
            style="width:100%"
          />
        {/if}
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

<!-- How to register the OAuth application "Sign in" needs, for the provider
     and host chosen above: where to go, what to fill in, what to copy back. -->
{#snippet oauthHelp()}
  {@const host = oauthHost.trim() || DEFAULT_HOSTS[oauthProvider]}
  <details class="oauth-help" open={!canOAuth}>
    <summary>How to register the OAuth application on {host}</summary>
    {#if canOAuth}
      <p class="oauth-note">
        Sign-in to {host} is already set up: this is only needed to use an OAuth application of your own.
        Its ID then replaces the current one {isSelfHosted
          ? 'under Self-hosted OAuth apps below'
          : `via VITE_${oauthProvider.toUpperCase()}_OAUTH_CLIENT_ID`}.
      </p>
    {/if}
    {#if oauthProvider === 'github'}
      <ol>
        <li>
          Open <a href="https://{host}/settings/applications/new" target="_blank" rel="noreferrer"
            >{host}/settings/applications/new</a
          >
          (for an organisation: its
          <em>Settings › Developer settings › OAuth Apps › New OAuth App</em>).
        </li>
        <li>
          Fill in:
          <dl class="oauth-fields">
            <dt>Application name</dt>
            <dd>Commitment</dd>
            <dt>Homepage URL</dt>
            <dd>Any URL, e.g. <code>https://{host}</code></dd>
            <dt>Authorization callback URL</dt>
            <dd>
              <code>http://127.0.0.1</code> — required by the form, but not used: Commitment signs in
              with a code instead of a redirect
            </dd>
            <dt>Enable Device Flow</dt>
            <dd><strong>Tick it</strong> — sign-in doesn't work without it</dd>
          </dl>
        </li>
        <li>Click <em>Register application</em>.</li>
        <li>
          Copy the <strong>Client ID</strong> and paste it into the client ID field above. Don't generate
          a client secret: none is needed.
        </li>
      </ol>
      <p class="oauth-note">
        Commitment asks for the <code>repo</code> and <code>read:user</code> scopes when you sign in.
      </p>
    {:else}
      <ol>
        <li>
          Open <a
            href="https://{host}/-/user_settings/applications"
            target="_blank"
            rel="noreferrer">{host}/-/user_settings/applications</a
          >
          (<em>Preferences › Applications</em>; an administrator can use
          <em>Admin › Applications</em>
          for the whole instance) and click <em>Add new application</em>.
        </li>
        <li>
          Fill in:
          <dl class="oauth-fields">
            <dt>Name</dt>
            <dd>Commitment</dd>
            <dt>Redirect URI</dt>
            <dd>
              <code>http://127.0.0.1</code> — required by the form, but not used: Commitment signs in
              with a code instead of a redirect
            </dd>
            <dt>Confidential</dt>
            <dd><strong>Untick it</strong> — Commitment can't keep a secret</dd>
            <dt>Device authorization grant</dt>
            <dd><strong>Tick it</strong> — this is how Commitment signs in</dd>
            <dt>Scopes</dt>
            <dd>Tick <code>api</code> and <code>read_user</code></dd>
          </dl>
        </li>
        <li>Click <em>Save application</em>.</li>
        <li>
          Copy the <strong>Application ID</strong> (not the secret) and paste it into the client ID field
          above.
        </li>
      </ol>
      <p class="oauth-note">
        If there's no <em>Device authorization grant</em> option, this GitLab is too old for Commitment's
        sign-in (it needs 17.x or later).
      </p>
    {/if}
    {#if !isSelfHosted}
      <p class="oauth-note">
        For builds of the app, the ID can be built in instead, with
        <code>VITE_{oauthProvider.toUpperCase()}_OAUTH_CLIENT_ID</code> in <code>.env</code>.
      </p>
    {/if}
  </details>
{/snippet}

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
  .oauth-clientid {
    margin-top: var(--spacing-2);
    display: flex;
    flex-direction: column;
    gap: var(--spacing-2);
  }
  .oauth-hint {
    margin-top: var(--spacing-2);
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
  }
  .oauth-clientid .oauth-hint {
    margin-top: 0;
  }
  .saved-clientids {
    margin-bottom: var(--spacing-3);
  }
  .saved-clientids h4 {
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
    margin-bottom: var(--spacing-1);
  }
  .clientids {
    list-style: none;
  }
  .clientid {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: var(--spacing-1) 0;
    border-bottom: 1px solid var(--color-border);
  }
  .ci-main {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .ci-host {
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
  }
  .ci-id {
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ci-edit {
    flex: 1;
    min-width: 0;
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
  .oauth-help {
    margin-top: var(--spacing-3);
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .oauth-help ol {
    margin: var(--spacing-2) 0 0;
    padding-left: 20px;
    display: flex;
    flex-direction: column;
    gap: var(--spacing-2);
    line-height: 1.5;
  }
  .oauth-help a {
    color: var(--color-accent-text);
  }
  .oauth-help code {
    font-family: var(--font-family-mono);
    font-size: 0.95em;
    padding: 0 4px;
    border-radius: var(--radius-sm);
    background: var(--color-bg-hover);
  }
  .oauth-fields {
    display: grid;
    grid-template-columns: max-content 1fr;
    gap: 4px var(--spacing-3);
    margin: 6px 0 0;
  }
  .oauth-fields dt {
    color: var(--color-text-primary);
    font-weight: var(--font-weight-medium);
  }
  .oauth-fields dd {
    margin: 0;
  }
  .oauth-note {
    margin: var(--spacing-2) 0 0;
    color: var(--color-text-muted);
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
  .acc-type {
    width: 96px;
    height: 24px;
    padding: 0 6px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-sm);
    background: var(--color-bg-input);
    color: var(--color-text-primary);
    font-size: var(--font-size-xs);
  }
</style>

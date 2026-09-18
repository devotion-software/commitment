<script lang="ts">
  import type { Provider } from '$lib/types';
  import { useAccounts } from '$lib/stores/accounts.svelte';
  import Modal from '$lib/components/Modal.svelte';
  import Select from '$lib/components/ui/Select.svelte';
  import ErrorMessage from '$lib/components/ErrorMessage.svelte';
  import CloseIcon from '$lib/components/icons/CloseIcon.svelte';

  let { open = $bindable(false) }: { open: boolean } = $props();

  const store = useAccounts();

  // New-account (PAT) form.
  let provider = $state<Provider>('github');
  let host = $state('github.com');
  let username = $state('');
  let token = $state('');
  let linkError = $state<string | null>(null);

  // SSH key generation.
  let keyName = $state('id_ed25519_commitment');
  let keyComment = $state('');
  let genError = $state<string | null>(null);

  $effect(() => {
    if (open) store.load();
  });

  const providerHosts: Record<Provider, string> = {
    github: 'github.com',
    gitlab: 'gitlab.com',
    bitbucket: 'bitbucket.org',
    generic: '',
  };

  function onProviderChange() {
    host = providerHosts[provider];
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
        token: token.trim(),
      });
      username = '';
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
</script>

<svelte:window onkeydown={(e) => open && e.key === 'Escape' && (open = false)} />

{#if open}
  <Modal label="Accounts and SSH keys" onbackdropclick={() => (open = false)}>
    <div
      class="dialog"
      role="dialog"
      tabindex="-1"
      aria-label="Accounts and SSH keys"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.stopPropagation()}
    >
      <header class="dialog-header">
        <h2>Accounts &amp; SSH Keys</h2>
        <button class="close" aria-label="Close" onclick={() => (open = false)}>
          <CloseIcon width={16} height={16} />
        </button>
      </header>

      <div class="body">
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
                  <span class="acc-host">{a.host}</span>
                </span>
                <span class="acc-auth">{a.authType}</span>
                <button class="mini danger" onclick={() => store.unlink(a.id)}>Unlink</button>
              </li>
            {:else}
              <li class="empty">No linked accounts</li>
            {/each}
          </ul>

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
                      store.uploadSshKey(
                        store.accounts[0].id,
                        k.comment || 'commitment',
                        k.publicKey,
                      )}>Upload</button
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
    </div>
  </Modal>
{/if}

<style>
  .dialog {
    width: min(560px, 94vw);
    max-height: 82vh;
    display: flex;
    flex-direction: column;
    background: var(--color-bg-overlay);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-overlay);
    overflow: hidden;
  }
  .dialog-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--spacing-3) var(--spacing-4);
    border-bottom: 1px solid var(--color-border);
  }
  .dialog-header h2 {
    font-size: var(--font-size-lg);
  }
  .close {
    display: flex;
    align-items: center;
    justify-content: center;
    padding: var(--spacing-1);
    border-radius: var(--radius-sm);
    color: var(--color-text-muted);
  }
  .close:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .body {
    overflow-y: auto;
    padding: var(--spacing-4);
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

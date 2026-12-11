<script lang="ts">
  import { untrack } from 'svelte';
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import Modal from '$lib/components/Modal.svelte';
  import Checkbox from '$lib/components/ui/Checkbox.svelte';
  import Select from '$lib/components/ui/Select.svelte';
  import CloseIcon from '$lib/components/icons/CloseIcon.svelte';
  import PullStrategySetting from '$lib/components/PullStrategySetting.svelte';

  let { repo, open = $bindable(false) }: { repo: RepoStore; open: boolean } = $props();

  // Local editable copies of the signing config, seeded when the dialog opens.
  let signCommits = $state(false);
  let signingKey = $state('');
  let format = $state('');
  let newPattern = $state('');

  // ── Remotes: each editable in place, removed after a second click ─────────
  let editing = $state<string | null>(null);
  let editName = $state('');
  let editUrl = $state('');
  let removing = $state<string | null>(null);

  function startEdit(name: string, url: string) {
    editing = name;
    editName = name;
    editUrl = url;
    removing = null;
  }

  async function saveRemote() {
    if (!editing) return;
    try {
      await repo.editRemote(editing, editName, editUrl);
      editing = null;
    } catch {
      // Shown by the store; the fields stay for another go.
    }
  }

  async function removeRemote(name: string) {
    if (removing !== name) {
      removing = name;
      return;
    }
    removing = null;
    await repo.removeRemote(name).catch(() => {});
  }

  // Seed local fields only on the open transition. `repo.signing` is read via
  // untrack() so a background refresh (which replaces the signing object) does
  // NOT re-run this effect and clobber the user's in-progress edits.
  $effect(() => {
    if (open) {
      untrack(() => {
        signCommits = repo.signing?.signCommits ?? false;
        signingKey = repo.signing?.signingKey ?? '';
        format = repo.signing?.format ?? '';
      });
      repo.loadSecretRules();
      repo.loadNotificationOptin();
    }
  });

  async function saveSigning() {
    await repo.setSigning(signCommits, signingKey.trim() || null, format || null);
  }

  async function addPattern() {
    const p = newPattern.trim();
    if (!p) return;
    await repo.lfsTrack(p);
    newPattern = '';
  }
</script>

<svelte:window onkeydown={(e) => open && e.key === 'Escape' && (open = false)} />

{#if open}
  <Modal label="Repository settings" onbackdropclick={() => (open = false)}>
    <div
      class="dialog"
      role="dialog"
      tabindex="-1"
      aria-label="Repository settings"
      onclick={(e) => e.stopPropagation()}
      onkeydown={() => {}}
    >
      <header class="dialog-header">
        <h2>Repository Settings</h2>
        <button class="close" aria-label="Close" onclick={() => (open = false)}>
          <CloseIcon width={16} height={16} />
        </button>
      </header>

      <div class="body">
        <!-- Remotes -->
        <section>
          <h3>Remotes</h3>
          <ul class="remotes">
            {#each repo.remotes as r (r.name)}
              <li class="remote">
                {#if editing === r.name}
                  <label class="field-row">
                    <span>Name</span>
                    <input class="field" aria-label="Remote name" bind:value={editName} />
                  </label>
                  <label class="field-row">
                    <span>URL</span>
                    <input
                      class="field mono"
                      aria-label="Remote URL"
                      bind:value={editUrl}
                      onkeydown={(e) => e.key === 'Enter' && saveRemote()}
                    />
                  </label>
                  <div class="section-actions">
                    <button class="ghost" onclick={() => (editing = null)}>Cancel</button>
                    <button
                      class="primary"
                      disabled={repo.busy || !editName.trim() || !editUrl.trim()}
                      onclick={saveRemote}>Save</button
                    >
                  </div>
                {:else}
                  <div class="remote-row">
                    <span class="remote-name">{r.name}</span>
                    <span class="remote-url mono" title={r.url}>{r.url}</span>
                    <button
                      class="mini"
                      disabled={repo.busy}
                      onclick={() => startEdit(r.name, r.url)}>Edit</button
                    >
                    <button
                      class="mini"
                      class:confirm={removing === r.name}
                      disabled={repo.busy}
                      title="Remove the remote and its remote branches here (nothing changes on the server)"
                      onclick={() => removeRemote(r.name)}
                      >{removing === r.name ? `Remove ${r.name}?` : 'Remove'}</button
                    >
                  </div>
                {/if}
              </li>
            {:else}
              <li class="empty">No remotes yet</li>
            {/each}
          </ul>
          <div class="section-actions">
            <button
              class="ghost"
              disabled={repo.busy}
              onclick={() => {
                open = false;
                repo.addRemoteOpen = true;
              }}>Add remote…</button
            >
          </div>
        </section>

        <PullStrategySetting path={repo.path} />

        <!-- Commit signing -->
        <section>
          <h3>Commit Signing</h3>
          <div class="check">
            <Checkbox id="sign-commits" bind:checked={signCommits} />
            <label for="sign-commits">Sign all commits</label>
          </div>
          <label class="field-row">
            <span>Signing key</span>
            <input class="field" placeholder="key id / path" bind:value={signingKey} />
          </label>
          <div class="field-row">
            <span>Format</span>
            <Select
              aria-label="Signing format"
              size="sm"
              bind:value={format}
              options={[
                { value: '', label: '(default)' },
                { value: 'openpgp', label: 'openpgp' },
                { value: 'ssh', label: 'ssh' },
                { value: 'x509', label: 'x509' },
              ]}
              style="flex:1"
            />
          </div>
          <div class="section-actions">
            <button class="primary" disabled={repo.busy} onclick={saveSigning}>Save signing</button>
          </div>
        </section>

        <!-- Git LFS -->
        <section>
          <h3>Git LFS</h3>
          <ul class="patterns">
            {#each repo.lfsPatterns as pattern (pattern)}
              <li>
                <span class="mono">{pattern}</span>
                <button class="mini" disabled={repo.busy} onclick={() => repo.lfsUntrack(pattern)}
                  >Untrack</button
                >
              </li>
            {:else}
              <li class="empty">No tracked patterns</li>
            {/each}
          </ul>
          <div class="field-row">
            <input
              class="field"
              placeholder="Pattern e.g. *.psd"
              bind:value={newPattern}
              onkeydown={(e) => e.key === 'Enter' && addPattern()}
            />
            <button class="mini" disabled={repo.busy} onclick={addPattern}>Track</button>
          </div>
          <div class="section-actions">
            <button class="ghost" disabled={repo.busy} onclick={() => repo.lfsPull()}
              >Pull LFS objects</button
            >
          </div>
        </section>

        <!-- Background notifications -->
        <section>
          <h3>Notifications</h3>
          <div class="check">
            <Checkbox
              id="notif-optin"
              checked={repo.notificationsEnabled}
              onchange={(c) => repo.setNotifications(c)}
            />
            <label for="notif-optin">Send notifications for this repository</label>
          </div>
          <p class="hint">
            Commitment checks in the background, even when no window is open, and tells you about
            failed pipelines, new commits to pull and the rest. Choose which in Settings ›
            Notifications.
          </p>
        </section>

        <!-- Secret detection -->
        <section>
          <h3>Secret Detection</h3>
          <p class="hint">Rules run against staged changes before each commit.</p>
          <ul class="rules">
            {#each repo.secretRules as rule (rule.id)}
              <li class="rule">
                <div class="rule-label">
                  <Checkbox
                    id="secret-rule-{rule.id}"
                    size="sm"
                    checked={!repo.disabledSecretRules.has(rule.id)}
                    onchange={(c) => repo.toggleSecretRule(rule.id, c)}
                  />
                  <label class="rule-name" for="secret-rule-{rule.id}">{rule.name}</label>
                </div>
                <span class="rule-conf {rule.confidence}">{rule.confidence}</span>
              </li>
            {/each}
          </ul>
        </section>
      </div>
    </div>
  </Modal>
{/if}

<style>
  .dialog {
    width: min(520px, 92vw);
    max-height: 80vh;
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
  .check {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    margin-bottom: var(--spacing-2);
    font-size: var(--font-size-sm);
  }
  .field-row {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    margin-bottom: var(--spacing-2);
    font-size: var(--font-size-sm);
  }
  .field-row span {
    width: 90px;
    color: var(--color-text-muted);
  }
  .field {
    flex: 1;
    padding: var(--spacing-1) var(--spacing-2);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    -webkit-user-select: text;
    user-select: text;
  }
  .field:focus {
    outline: none;
    border-color: var(--color-accent);
  }
  .section-actions {
    display: flex;
    justify-content: flex-end;
    gap: var(--spacing-2);
    margin-top: var(--spacing-2);
  }
  .remotes {
    list-style: none;
  }
  .remote {
    padding: var(--spacing-1) 0;
  }
  .remote-row {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    font-size: var(--font-size-sm);
  }
  .remote-name {
    font-weight: var(--font-weight-medium);
    flex-shrink: 0;
  }
  .remote-url {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--color-text-muted);
  }
  .mini.confirm {
    border-color: var(--color-danger);
    color: var(--color-danger);
  }
  .patterns {
    list-style: none;
    margin-bottom: var(--spacing-2);
  }
  .patterns li {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--spacing-1) 0;
    font-size: var(--font-size-sm);
  }
  .empty {
    color: var(--color-text-disabled);
  }
  .mono {
    font-family: var(--font-family-mono);
  }
  .hint {
    color: var(--color-text-muted);
    font-size: var(--font-size-sm);
    margin-bottom: var(--spacing-2);
  }
  .rules {
    list-style: none;
  }
  .rule {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--spacing-1) 0;
  }
  .rule-label {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    font-size: var(--font-size-sm);
    cursor: pointer;
  }
  .rule-conf {
    font-size: 9px;
    text-transform: uppercase;
    padding: 0 4px;
    border-radius: var(--radius-xs);
  }
  .rule-conf.high {
    background: var(--color-danger-subtle);
    color: var(--color-danger);
  }
  .rule-conf.medium {
    background: var(--color-warning-subtle);
    color: var(--color-warning);
  }
  .rule-conf.low {
    background: var(--color-bg-active);
    color: var(--color-text-muted);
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
  .ghost {
    padding: var(--spacing-1) var(--spacing-4);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    color: var(--color-text-secondary);
  }
  .ghost:hover:not(:disabled) {
    background: var(--color-bg-hover);
  }
  .mini {
    padding: var(--spacing-1) var(--spacing-2);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    font-size: var(--font-size-xs);
    color: var(--color-text-secondary);
  }
  .mini:hover:not(:disabled) {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .mini:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
</style>

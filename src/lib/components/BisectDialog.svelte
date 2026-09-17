<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';

  let { repo, open = $bindable(false) }: { repo: RepoStore; open: boolean } = $props();

  let good = $state('');
  let bad = $state('HEAD');
  let error = $state<string | null>(null);

  $effect(() => {
    if (open) {
      good = '';
      bad = 'HEAD';
      error = null;
    }
  });

  async function start() {
    if (!good.trim() || !bad.trim()) {
      error = 'Enter both a good and a bad revision.';
      return;
    }
    try {
      await repo.bisectStart(good.trim(), bad.trim());
      open = false;
    } catch (e) {
      error = (e as { message?: string })?.message ?? String(e);
    }
  }
</script>

{#if open}
  <div
    class="overlay"
    role="button"
    tabindex="-1"
    aria-label="Close bisect dialog"
    onclick={() => (open = false)}
    onkeydown={(e) => e.key === 'Escape' && (open = false)}
  >
    <div
      class="dialog"
      role="dialog"
      tabindex="-1"
      aria-label="Start bisect"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => e.stopPropagation()}
    >
      <header><h2>Start Bisect</h2></header>
      <p class="hint">
        Bisect checks out commits between a known-good and known-bad revision so you can find where
        a change was introduced.
      </p>
      {#if error}<div class="error">{error}</div>{/if}
      <label class="field-row">
        <span>Good</span>
        <input class="field" placeholder="commit / tag / branch" bind:value={good} />
      </label>
      <label class="field-row">
        <span>Bad</span>
        <input class="field" bind:value={bad} />
      </label>
      <footer>
        <button class="ghost" onclick={() => (open = false)}>Cancel</button>
        <button class="primary" disabled={repo.busy} onclick={start}>Start</button>
      </footer>
    </div>
  </div>
{/if}

<style>
  .overlay {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.35);
    display: flex;
    justify-content: center;
    align-items: flex-start;
    padding-top: 14vh;
    z-index: 1000;
  }
  .dialog {
    width: min(460px, 92vw);
    background: var(--color-bg-overlay);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-overlay);
    padding: var(--spacing-4);
    display: flex;
    flex-direction: column;
    gap: var(--spacing-3);
  }
  h2 {
    font-size: var(--font-size-lg);
  }
  .hint {
    color: var(--color-text-muted);
    font-size: var(--font-size-sm);
  }
  .error {
    padding: var(--spacing-2);
    background: var(--color-danger-subtle);
    color: var(--color-danger);
    border-radius: var(--radius-sm);
    font-size: var(--font-size-sm);
  }
  .field-row {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    font-size: var(--font-size-sm);
  }
  .field-row span {
    width: 44px;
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
  footer {
    display: flex;
    justify-content: flex-end;
    gap: var(--spacing-2);
  }
  .ghost {
    padding: var(--spacing-1) var(--spacing-4);
    border-radius: var(--radius-md);
    color: var(--color-text-secondary);
  }
  .ghost:hover {
    background: var(--color-bg-hover);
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
</style>

<script lang="ts">
  import { useAccounts } from '$lib/stores/accounts.svelte';
  import Modal from '$lib/components/Modal.svelte';
  import AccountsPanel from '$lib/components/settings/AccountsPanel.svelte';
  import CloseIcon from '$lib/components/icons/CloseIcon.svelte';

  let { open = $bindable(false) }: { open: boolean } = $props();

  const store = useAccounts();

  $effect(() => {
    if (open) store.load();
  });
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
        <AccountsPanel />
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
  }
</style>

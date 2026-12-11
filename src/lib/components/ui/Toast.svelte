<!--
  Toast — renders a stack of ephemeral notifications in the bottom-right corner.
  Reads from the toast store; each toast auto-dismisses after its duration.
-->
<script lang="ts">
  import { toast as toastMotion } from '$lib/util/motion';
  import { useToast } from '$lib/stores/toast.svelte';
  import CheckIcon from '$lib/components/icons/CheckIcon.svelte';
  import CloseIcon from '$lib/components/icons/CloseIcon.svelte';
  import WarningIcon from '$lib/components/icons/WarningIcon.svelte';
  import InfoCircleIcon from '$lib/components/icons/InfoCircleIcon.svelte';
  import CopyIcon from '$lib/components/icons/CopyIcon.svelte';
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import { displayChord } from '$lib/keybindings/keymap';

  const toastStore = useToast();
  const kb = useKeybindings();
  /** The action's shortcut, for its tooltip. */
  const actionKey = $derived(kb.chordFor('toast-action'));

  /** Toasts whose message was just copied: their copy button shows a tick. */
  let copied = $state<Record<string, boolean>>({});
  async function copyMessage(id: string, text: string) {
    try {
      await navigator.clipboard.writeText(text);
    } catch {
      return; // Nothing copied: the button stays as it is.
    }
    copied[id] = true;
    setTimeout(() => delete copied[id], 1500);
  }
</script>

<div class="toast-stack" aria-live="polite" aria-atomic="false">
  {#each toastStore.toasts as toast (toast.id)}
    <div
      class="toast toast--{toast.type}"
      transition:toastMotion
      role={toast.type === 'error' ? 'alert' : 'status'}
      aria-label="{toast.type}: {toast.message}"
      onpointerenter={() => toastStore.hold(toast.id)}
      onpointerleave={() => toastStore.release(toast.id)}
      onfocusin={() => toastStore.hold(toast.id)}
      onfocusout={() => toastStore.release(toast.id)}
    >
      <span class="toast-icon" aria-hidden="true">
        {#if toast.type === 'success'}
          <CheckIcon width={13} height={13} strokeWidth={2.5} />
        {:else if toast.type === 'error'}
          <CloseIcon width={13} height={13} strokeWidth={2.5} />
        {:else if toast.type === 'warning'}
          <WarningIcon width={13} height={13} />
        {:else}
          <InfoCircleIcon width={13} height={13} />
        {/if}
      </span>
      <span class="toast-message">{toast.message}</span>
      {#if toast.action}
        <button
          class="toast-action"
          title={actionKey ? `${toast.action.label} (${displayChord(actionKey)})` : undefined}
          onclick={() => {
            toast.action?.onClick();
            toastStore.dismiss(toast.id);
          }}
        >
          {toast.action.label}
        </button>
      {/if}
      {#if toast.type === 'error'}
        <button
          class="toast-copy"
          class:copied={copied[toast.id]}
          onclick={() =>
            copyMessage(
              toast.id,
              toast.detail ? `${toast.message}\n\n${toast.detail}` : toast.message,
            )}
          aria-label={copied[toast.id] ? 'Copied' : 'Copy error message'}
          title={copied[toast.id] ? 'Copied' : 'Copy'}
        >
          {#if copied[toast.id]}
            <CheckIcon width={11} height={11} strokeWidth={2.75} />
          {:else}
            <CopyIcon width={11} height={11} />
          {/if}
        </button>
      {/if}
      <button
        class="toast-dismiss"
        onclick={() => toastStore.dismiss(toast.id)}
        aria-label="Dismiss notification"
        title="Dismiss"><CloseIcon width={10} height={10} strokeWidth={2.5} /></button
      >
    </div>
  {/each}
</div>

<style>
  .toast-stack {
    position: fixed;
    bottom: var(--spacing-4);
    right: var(--spacing-4);
    z-index: 1000;
    display: flex;
    flex-direction: column;
    gap: var(--spacing-2);
    pointer-events: none;
    max-width: 360px;
    width: calc(100vw - var(--spacing-8));
  }

  .toast {
    display: flex;
    align-items: flex-start;
    gap: var(--spacing-2);
    padding: var(--spacing-3) var(--spacing-3);
    border-radius: var(--radius-md);
    border: 1px solid var(--color-border);
    box-shadow: var(--shadow-overlay);
    background: var(--color-bg-overlay);
    pointer-events: auto;
  }

  .toast--info {
    border-left: 3px solid var(--color-accent);
  }

  .toast--success {
    border-left: 3px solid var(--color-success);
  }

  .toast--error {
    border-left: 3px solid var(--color-danger);
  }

  .toast--warning {
    border-left: 3px solid var(--color-warning);
  }

  .toast-icon {
    flex-shrink: 0;
    font-size: var(--font-size-sm);
    line-height: 1.4;
  }

  .toast--info .toast-icon {
    color: var(--color-accent);
  }
  .toast--success .toast-icon {
    color: var(--color-success);
  }
  .toast--error .toast-icon {
    color: var(--color-danger);
  }
  .toast--warning .toast-icon {
    color: var(--color-warning);
  }

  .toast-message {
    flex: 1;
    font-size: var(--font-size-sm);
    font-family: var(--font-family-ui);
    color: var(--color-text-primary);
    line-height: var(--line-height-normal);
    word-break: break-word;
    /* Multi-line messages (a hook's output) keep their lines. */
    white-space: pre-line;
    max-height: 40vh;
    overflow-y: auto;
  }

  .toast-action {
    flex-shrink: 0;
    padding: 2px var(--spacing-2);
    background: var(--color-accent-subtle);
    border: 1px solid var(--color-accent);
    border-radius: var(--radius-sm);
    font-size: var(--font-size-xs);
    font-family: var(--font-family-ui);
    color: var(--color-accent);
    cursor: pointer;
    white-space: nowrap;
    transition:
      background var(--transition-fast),
      color var(--transition-fast);
  }

  .toast-action:hover {
    background: var(--color-accent);
    color: var(--color-text-on-accent);
  }

  .toast-copy {
    flex-shrink: 0;
    width: 18px;
    height: 18px;
    display: flex;
    align-items: center;
    justify-content: center;
    color: var(--color-text-muted);
    background: transparent;
    border: none;
    border-radius: var(--radius-sm);
    cursor: pointer;
    padding: 0;
    opacity: 0.7;
    transition:
      color var(--transition-fast),
      background var(--transition-fast),
      opacity var(--transition-fast);
  }

  .toast-copy.copied {
    color: var(--color-success);
    opacity: 1;
  }

  .toast-copy:hover {
    color: var(--color-text-primary);
    background: var(--color-bg-hover);
    opacity: 1;
  }

  .toast-dismiss {
    flex-shrink: 0;
    width: 18px;
    height: 18px;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
    background: transparent;
    border: none;
    border-radius: var(--radius-sm);
    cursor: pointer;
    line-height: 1;
    padding: 0;
    transition:
      color var(--transition-fast),
      background var(--transition-fast);
  }

  .toast-dismiss:hover {
    color: var(--color-text-primary);
    background: var(--color-bg-hover);
  }
</style>

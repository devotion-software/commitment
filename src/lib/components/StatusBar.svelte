<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import { useToast } from '$lib/stores/toast.svelte';
  import { actionLabel, type ErrorAction } from '$lib/errors';

  // Branch, upstream and sync state live in the header. The status bar is
  // only shown during an in-progress merge/rebase with conflicts. Failures pop
  // up as error toasts that stay until dismissed, with the step that fixes
  // them when there is one.
  let { repo, onManageAccounts }: { repo: RepoStore; onManageAccounts?: () => void } = $props();

  const toast = useToast();

  // Each failure is a new event (`n`), so the same error twice shows twice.
  let shown = 0;
  $effect(() => {
    const ev = repo.errorEvent;
    if (!ev || ev.n === shown) return;
    shown = ev.n;
    const run = actionFor(ev.error.action, ev.retry, ev.skipHooks ?? null);
    toast.addToast(
      ev.error.message,
      'error',
      0,
      run ? { label: actionLabel(ev.error.action!), onClick: run } : undefined,
      ev.error.detail,
    );
  });

  function actionFor(
    action: ErrorAction | null,
    retry: (() => unknown) | null,
    skipHooks: (() => unknown) | null,
  ) {
    // A failure is shown by the store again; nothing more to catch here.
    const quietly = (p: unknown) => Promise.resolve(p).catch(() => {});
    switch (action) {
      case 'link-account':
        return onManageAccounts ?? null;
      case 'pull':
        return () => quietly(repo.pull());
      case 'retry':
        return retry ? () => quietly(retry()) : null;
      case 'skip-hooks':
        return skipHooks ? () => quietly(skipHooks()) : null;
      default:
        return null;
    }
  }
</script>

{#if repo.resolving}
  <div class="status-bar" role="status">
    <span class="conflict-tag"
      >{repo.operation.kind} · {repo.operation.conflicted.length} conflicts</span
    >
  </div>
{/if}

<style>
  .status-bar {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    height: var(--statusbar-height);
    padding: 0 var(--spacing-2) 0 var(--spacing-3);
    background: var(--color-bg-secondary);
    border-top: 1px solid var(--color-border);
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
  }

  .conflict-tag {
    padding: 0 var(--spacing-2);
    border-radius: var(--radius-sm);
    background: var(--color-warning-subtle);
    color: var(--color-warning);
    text-transform: capitalize;
  }
</style>

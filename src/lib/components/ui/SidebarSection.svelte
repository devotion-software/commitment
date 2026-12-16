<script lang="ts">
  import type { Snippet } from 'svelte';
  import ChevronIcon from '$lib/components/icons/ChevronIcon.svelte';
  import { useSidebarSections } from '$lib/stores/sidebarSections.svelte';

  interface Props {
    /** Stable id used to persist the collapsed state. */
    id: string;
    title: string;
    /** Optional item count, shown muted beside the title. */
    count?: number;
    /** Header actions (e.g. an add button), revealed on hover/focus. */
    actions?: Snippet;
    children: Snippet;
  }

  let { id, title, count, actions, children }: Props = $props();

  const sections = useSidebarSections();
  const collapsed = $derived(sections.isCollapsed(id));
</script>

<section class="sb-section">
  <div class="sb-head" class:collapsed>
    <button class="sb-toggle" aria-expanded={!collapsed} onclick={() => sections.toggle(id)}>
      <ChevronIcon direction={collapsed ? 'right' : 'down'} width={12} height={12} />
      <span class="sb-title">{title}</span>
      {#if count !== undefined}<span class="sb-count">{count}</span>{/if}
    </button>
    {#if actions}
      <span class="sb-actions">{@render actions()}</span>
    {/if}
  </div>
  {#if !collapsed}
    {@render children()}
  {/if}
</section>

<style>
  .sb-section + :global(.sb-section) {
    margin-top: var(--spacing-1);
  }

  .sb-head {
    display: flex;
    align-items: center;
    padding: var(--spacing-1) var(--spacing-1) 0 var(--spacing-1);
  }
  /* Nothing below it: as much space under the header as over it, so it sits
     centred in its card. */
  .sb-head.collapsed {
    padding-bottom: var(--spacing-1);
  }

  .sb-toggle {
    display: flex;
    align-items: center;
    gap: var(--spacing-1);
    flex: 1;
    min-width: 0;
    height: 24px;
    padding: 0 var(--spacing-1);
    border-radius: var(--radius-sm);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--color-text-muted);
    text-align: left;
  }
  .sb-toggle:hover {
    color: var(--color-text-primary);
  }

  .sb-count {
    font-weight: var(--font-weight-normal);
    color: var(--color-text-disabled);
  }

  /* Header actions stay out of sight until the header is hovered or focused. */
  .sb-actions {
    display: flex;
    align-items: center;
    opacity: 0;
    transition: opacity var(--transition-fast);
  }
  .sb-head:hover .sb-actions,
  .sb-head:focus-within .sb-actions {
    opacity: 1;
  }
</style>

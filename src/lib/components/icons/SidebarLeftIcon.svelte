<script lang="ts">
  interface Props {
    class?: string;
    /** The sidebar is expanded: its pane is filled in. */
    active?: boolean;
  }
  let { class: className = '', active = false }: Props = $props();
</script>

<svg width="15" height="15" viewBox="0 0 15 15" fill="none" aria-hidden="true" class={className}>
  <rect x="1" y="1" width="13" height="13" rx="2" stroke="currentColor" stroke-width="1.2" />
  <line x1="5" y1="1" x2="5" y2="14" stroke="currentColor" stroke-width="1.2" />
  {#if active}
    <rect x="1.6" y="1.6" width="2.8" height="11.8" rx="1" fill="currentColor" />
  {/if}
</svg>

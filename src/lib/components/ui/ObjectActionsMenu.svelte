<script lang="ts">
  import ContextMenu from './ContextMenu.svelte';
  import CtxItem from './CtxItem.svelte';
  import CtxSep from './CtxSep.svelte';
  import type { ObjectAction } from '$lib/util/objectActions';

  /** An object's context menu, drawn from its action set (objectActions.ts):
   *  an item closes the menu, then runs. */
  let {
    x,
    y,
    actions,
    onclose,
  }: { x: number; y: number; actions: ObjectAction[]; onclose: () => void } = $props();
</script>

<ContextMenu {x} {y} open {onclose}>
  {#each actions as a, i (a.id)}
    {#if a.sep && i > 0}<CtxSep />{/if}
    <CtxItem
      disabled={a.disabled}
      danger={a.danger}
      shortcut={a.shortcut ?? null}
      onclick={() => {
        // Started before the menu closes: the action keeps what it needs.
        void a.run();
        onclose();
      }}>{a.label}</CtxItem
    >
  {/each}
</ContextMenu>

<script lang="ts">
  import { fade } from '$lib/util/motion';
  import { portal } from '$lib/actions/portal';
  import { restoreFocus } from '$lib/actions/restoreFocus';

  interface Props {
    zindex?: number;
    label?: string;
    onbackdropclick?: () => void;
    children: import('svelte').Snippet;
  }

  const { zindex = 300, label, onbackdropclick, children }: Props = $props();

  let mousedownOnBackdrop = false;
</script>

<div
  class="modal-backdrop motion-fade"
  out:fade|global
  style="z-index: {zindex}"
  role="dialog"
  aria-modal="true"
  aria-label={label}
  tabindex="-1"
  onmousedown={(e) => {
    mousedownOnBackdrop = e.target === e.currentTarget;
  }}
  onclick={(e) => {
    if (e.target === e.currentTarget && mousedownOnBackdrop) onbackdropclick?.();
  }}
  onkeydown={(e) => {
    if ((e.key === 'Enter' || e.key === ' ') && e.target === e.currentTarget) onbackdropclick?.();
  }}
  use:portal
  use:restoreFocus
>
  {@render children()}
</div>

<style>
  .modal-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.45);
    -webkit-backdrop-filter: blur(var(--modal-backdrop-blur, 4px));
    backdrop-filter: blur(var(--modal-backdrop-blur, 4px));
    display: flex;
    align-items: center;
    justify-content: center;
  }
</style>

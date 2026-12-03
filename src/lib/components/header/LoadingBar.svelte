<!--
  LoadingBar — a thin accent bar along the bottom edge of the title bar that
  runs while anything is loading (any backend call in flight for longer than a
  moment; see the activity store). It sits over the title bar's border, so it
  never moves the layout.
-->
<script lang="ts">
  import { useActivity } from '$lib/stores/activity.svelte';

  const activity = useActivity();
</script>

<div
  class="loading-bar"
  class:on={activity.visible}
  role="progressbar"
  aria-label="Loading"
  aria-hidden={!activity.visible}
  aria-busy={activity.visible}
>
  <div class="runner"></div>
</div>

<style>
  .loading-bar {
    position: absolute;
    left: 0;
    right: 0;
    bottom: -1px;
    height: 2px;
    overflow: hidden;
    pointer-events: none;
    opacity: 0;
    transition: opacity 200ms var(--ease-out);
  }
  .loading-bar.on {
    opacity: 1;
    transition-duration: 80ms;
  }

  .runner {
    position: absolute;
    top: 0;
    bottom: 0;
    left: 0;
    width: 35%;
    border-radius: 1px;
    background: var(--color-accent);
    transform: translateX(-100%);
  }
  .on .runner {
    animation: run 1.1s cubic-bezier(0.45, 0, 0.25, 1) infinite;
  }

  @keyframes run {
    from {
      transform: translateX(-100%);
    }
    to {
      transform: translateX(290%);
    }
  }

  /* Reduced motion: a steady full-width bar instead of a moving one. */
  @media (prefers-reduced-motion: reduce) {
    .runner {
      width: 100%;
      opacity: 0.7;
      transform: none !important;
    }
  }
  :global(:root[data-motion='reduced']) .runner {
    width: 100%;
    opacity: 0.7;
    transform: none !important;
  }
</style>

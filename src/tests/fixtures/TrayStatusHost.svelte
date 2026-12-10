<script lang="ts">
  import { trackTrayStatus } from '$lib/stores/trayStatus.svelte';

  let path = $state<string | null>(null);
  trackTrayStatus(() => path);

  export function open(p: string | null) {
    path = p;
  }
</script>

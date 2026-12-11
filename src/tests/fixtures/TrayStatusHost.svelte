<script lang="ts">
  import { trackTrayStatus } from '$lib/stores/trayStatus.svelte';
  import { useRepo } from '$lib/stores/repo.svelte';

  let path = $state<string | null>(null);
  trackTrayStatus(() => path);

  /** As the app opens one: its store first (ActiveRepoStore.open). */
  export function open(p: string | null) {
    if (p) useRepo(p);
    path = p;
  }
</script>

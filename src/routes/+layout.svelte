<script lang="ts">
  import '$lib/../styles/variables.css';
  import '$lib/../styles/base.css';
  import '$lib/../styles/themes/light.css';
  import '$lib/../styles/themes/dark.css';
  import '$lib/../styles/themes/high-contrast.css';
  import { useTheme } from '$lib/stores/theme.svelte';
  import Toast from '$lib/components/ui/Toast.svelte';

  const theme = useTheme();
  $effect(() => {
    theme.apply();
  });

  let { children } = $props();
</script>

{@render children()}
<Toast />

<script lang="ts">
  import '$lib/../styles/variables.css';
  import '$lib/../styles/base.css';
  import '$lib/../styles/themes/light.css';
  import '$lib/../styles/themes/dark.css';
  import '$lib/../styles/themes/high-contrast.css';
  import '$lib/../styles/themes/flat.css';
  import '$lib/../styles/themes/graphite.css';
  import '$lib/../styles/themes/espresso.css';
  import '$lib/../styles/themes/daylight.css';
  import '$lib/../styles/themes/appearance.css';
  import '$lib/../styles/fonts';
  import { useTheme } from '$lib/stores/theme.svelte';
  import { usePreferences } from '$lib/stores/preferences.svelte';
  import { applyAppearance } from '$lib/appearance';
  import Toast from '$lib/components/ui/Toast.svelte';

  const theme = useTheme();
  $effect(() => {
    theme.apply();
  });

  // Appearance attributes. Until preferences have loaded, keep what app.html
  // restored from the last session rather than flashing the defaults.
  const prefs = usePreferences();
  $effect(() => {
    if (prefs.loaded) applyAppearance(prefs.current);
  });

  let { children } = $props();
</script>

{@render children()}
<Toast />

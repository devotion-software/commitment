<script lang="ts">
  import type { RepoTab } from '$lib/types';
  import { useRepo } from '$lib/stores/repo.svelte';
  import Sidebar from './Sidebar.svelte';
  import ChangesView from './ChangesView.svelte';
  import DiffViewer from './DiffViewer.svelte';
  import StatusBar from './StatusBar.svelte';

  let { tab }: { tab: RepoTab } = $props();

  // One store per repo path; re-derives when the active tab changes.
  const repo = $derived(useRepo(tab.path));

  // Load on first mount / whenever the repo changes and has no data yet.
  $effect(() => {
    if (repo.status === null && !repo.loading) {
      repo.refresh();
    }
  });
</script>

<div class="repo-view">
  <Sidebar {repo} />
  <div class="center">
    <div class="split">
      <div class="changes-col"><ChangesView {repo} /></div>
      <div class="diff-col"><DiffViewer diff={repo.diff} /></div>
    </div>
    <StatusBar {repo} />
  </div>
</div>

<style>
  .repo-view {
    display: flex;
    height: 100%;
    min-height: 0;
  }

  .center {
    display: flex;
    flex-direction: column;
    flex: 1;
    min-width: 0;
  }

  .split {
    display: flex;
    flex: 1;
    min-height: 0;
  }

  .changes-col {
    width: 320px;
    min-width: 240px;
    border-right: 1px solid var(--color-border);
  }

  .diff-col {
    flex: 1;
    min-width: 0;
  }
</style>

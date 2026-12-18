<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';

  /** Pull requests / Checks with no GitHub, GitLab or Bitbucket remote: say
   *  why, and offer the way on (publish it to GitHub or add a remote when it
   *  has none; else add one, or edit the ones there are). */
  let { repo, what, hosts }: { repo: RepoStore; what: string; hosts: string } = $props();
</script>

<div class="empty-view">
  {#if repo.remotes.length}
    <p>
      No {what} here: this repository's {repo.remotes.length === 1
        ? "remote isn't"
        : "remotes aren't"}
      on {hosts}. Add one that is to see its {what}.
    </p>
  {:else}
    <p>
      No {what} here: this repository has no remote yet. Add one on {hosts} to see its {what}.
    </p>
  {/if}
  <div class="empty-actions">
    {#if !repo.remotes.length}
      <button class="empty-btn primary" onclick={() => (repo.publishOpen = true)}
        >Publish to GitHub…</button
      >
    {/if}
    <button
      class="empty-btn"
      class:primary={repo.remotes.length > 0}
      onclick={() => (repo.addRemoteOpen = true)}>Add remote…</button
    >
    {#if repo.remotes.length}
      <button class="empty-btn" onclick={() => (repo.settingsOpen = true)}>Edit remotes…</button>
    {/if}
  </div>
</div>

<style>
  .empty-view {
    padding: var(--spacing-4);
    font-size: var(--font-size-sm);
    color: var(--color-text-faint);
  }
  .empty-view p {
    margin: 0;
  }
  .empty-actions {
    display: flex;
    gap: var(--spacing-2);
    margin-top: var(--spacing-3);
  }
  .empty-btn {
    padding: var(--spacing-1) var(--spacing-3);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: var(--color-bg-primary);
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .empty-btn:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .empty-btn.primary {
    border-color: var(--color-accent);
    color: var(--color-accent);
  }
</style>

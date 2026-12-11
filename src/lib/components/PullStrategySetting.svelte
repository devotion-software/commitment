<!--
  PullStrategySetting — Repository Settings › When pulling: what a pull does
  when the branch and its remote both have new commits (merge, rebase, or only
  fast-forward), for this repository and for every repository. Written to git's
  own config (pull.rebase / pull.ff), so the command line agrees.
-->
<script lang="ts">
  import Select from '$lib/components/ui/Select.svelte';
  import {
    pullSettings,
    setPullStrategy,
    type PullSettings,
    type PullStrategy,
  } from '$lib/commands/git';

  let { path }: { path: string } = $props();

  let settings = $state<PullSettings | null>(null);
  let error = $state<string | null>(null);

  const WORDS: Record<PullStrategy, string> = {
    merge: 'Merge',
    rebase: 'Rebase',
    fastForwardOnly: 'Fast-forward only',
  };
  const DEFAULT = '';

  $effect(() => {
    const p = path;
    pullSettings(p)
      .then((s) => (settings = s))
      .catch((e) => (error = String((e as { message?: string })?.message ?? e)));
  });

  function options(fallback: string) {
    return [
      { value: DEFAULT, label: fallback },
      { value: 'merge', label: 'Merge (a merge commit joins them)' },
      { value: 'rebase', label: 'Rebase (your commits go on top)' },
      { value: 'fastForwardOnly', label: 'Fast-forward only (leave it to you)' },
    ];
  }

  async function set(level: 'repo' | 'global', value: string) {
    error = null;
    try {
      settings = await setPullStrategy(path, level, (value || null) as PullStrategy | null);
    } catch (e) {
      error = String((e as { message?: string })?.message ?? e);
    }
  }
</script>

<section>
  <h3>When Pulling</h3>
  <p class="hint">When your branch and its remote branch both have new commits.</p>
  {#if settings}
    <div class="field-row">
      <span>This repository</span>
      <Select
        aria-label="When pulling, in this repository"
        size="sm"
        value={settings.repo ?? DEFAULT}
        options={options(
          `As for all repositories (${WORDS[settings.global ?? 'merge'].toLowerCase()})`,
        )}
        onchange={(v) => set('repo', v)}
        style="flex:1"
      />
    </div>
    <div class="field-row">
      <span>All repositories</span>
      <Select
        aria-label="When pulling, in all repositories"
        size="sm"
        value={settings.global ?? DEFAULT}
        options={options("Git's default (merge)")}
        onchange={(v) => set('global', v)}
        style="flex:1"
      />
    </div>
    <p class="hint">
      Saved in git's own settings (<code>pull.rebase</code>, <code>pull.ff</code>), so
      <code>git pull</code> does the same. Pulls here now:
      <strong>{WORDS[settings.effective].toLowerCase()}</strong>.
    </p>
  {/if}
  {#if error}<p class="error" role="alert">{error}</p>{/if}
</section>

<style>
  /* As Repository Settings' own sections. */
  h3 {
    font-size: var(--font-size-md);
    margin-bottom: var(--spacing-2);
  }
  .hint {
    margin: 0 0 var(--spacing-2);
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
  }
  .field-row {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    margin-bottom: var(--spacing-2);
    font-size: var(--font-size-sm);
  }
  .field-row > span {
    width: 120px;
    flex-shrink: 0;
    color: var(--color-text-muted);
  }
  .error {
    color: var(--color-danger);
    font-size: var(--font-size-xs);
  }
  code {
    font-family: var(--font-mono);
    font-size: 0.95em;
  }
</style>

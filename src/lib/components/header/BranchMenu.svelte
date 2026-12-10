<!--
  BranchMenu — right-click on the branch in the title bar: what you'd do with
  the branch you're on. Copy its name, switch branch or go back to main (or,
  once it's merged and gone from the remote, back to its base, deleting it),
  rebase it onto main,
  fetch / pull / push, open a pull request for it, or see it in Branches.
  Each item shows its keycap from the user's bindings.
-->
<script lang="ts">
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import ContextMenu from '$lib/components/ui/ContextMenu.svelte';
  import CtxItem from '$lib/components/ui/CtxItem.svelte';
  import CtxSep from '$lib/components/ui/CtxSep.svelte';
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import { useToast } from '$lib/stores/toast.svelte';
  import { copyText, openExternal } from '$lib/util/os';
  import { newPullRequestUrl, plural } from '$lib/util/wording';
  import { tick } from 'svelte';

  interface Props {
    repo: RepoStore;
    x: number;
    y: number;
    onclose: () => void;
  }

  let { repo, x, y, onclose }: Props = $props();

  const kb = useKeybindings();
  const toast = useToast();

  const status = $derived(repo.status);
  const branch = $derived(status?.detached ? null : (status?.branch ?? null));
  const main = $derived(repo.mainBranch);
  const remote = $derived(repo.syncRemote);
  const hasRemote = $derived(repo.remotes.length > 0);
  const ahead = $derived(status?.ahead ?? 0);
  const behind = $derived(status?.behind ?? 0);
  /** Merged, and the remote deleted it: offer the way back to its base. */
  const merged = $derived(
    !!(branch && status?.upstreamGone && status.mergedInto && status.baseBranch),
  );

  /** Where a pull request for this branch would go: needs a forge remote, the
   *  branch on it, and a base that isn't the branch itself. */
  const prUrl = $derived.by(() => {
    if (!branch || !status?.upstream || !repo.hasForge) return null;
    const base = repo.remoteOverview?.base ?? main;
    if (!base || base === branch || repo.remoteOverview?.onBase) return null;
    const r =
      repo.remotes.find((r) => r.name === status.upstream?.split('/')[0]) ??
      repo.remotes.find((r) => r.name === remote);
    return r ? newPullRequestUrl(r.url, branch, base) : null;
  });

  /** Close, then run: the menu shouldn't linger over a dialog or a toast. */
  function act(fn: () => unknown) {
    return () => {
      onclose();
      void Promise.resolve()
        .then(fn)
        .catch(() => {
          // Shown by the store (repo.error).
        });
    };
  }

  async function switchToMain() {
    if (main) await repo.checkout(main);
  }

  /** Rebase onto main: in Branches, which shows the commits it would move. */
  async function rebaseOntoMain() {
    if (repo.view !== 'branches') {
      await repo.setView('branches');
      await tick();
    }
    repo.branchAction = { kind: 'rebase-base', n: (repo.branchAction?.n ?? 0) + 1 };
  }

  async function leaveMerged() {
    const { branch: gone, base, pulled } = await repo.leaveMergedBranch();
    const brought = pulled ? `, brought ${plural(pulled, 'new commit')} into ${base}` : '';
    toast.addToast(`Switched to ${base}${brought} and deleted ${gone}.`, 'success', 4000);
  }
</script>

<ContextMenu {x} {y} open minWidth={220} {onclose}>
  <CtxItem
    disabled={!branch}
    shortcut={kb.chordFor('copy-branch-name')}
    onclick={act(() => branch && copyText(branch, `Copied ${branch}`))}>Copy branch name</CtxItem
  >
  <CtxSep />
  <CtxItem
    disabled={repo.busy}
    shortcut={kb.chordFor('switch-branch')}
    onclick={act(() => (repo.branchPickerOpen = true))}>Switch branch…</CtxItem
  >
  {#if merged}
    <CtxItem disabled={repo.busy} onclick={act(leaveMerged)}
      >Switch to {status?.baseBranch} and delete branch</CtxItem
    >
  {/if}
  {#if main}
    <CtxItem
      disabled={repo.busy || branch === main}
      shortcut={kb.chordFor('switch-to-main')}
      onclick={act(switchToMain)}>Switch to {main}</CtxItem
    >
    {#if branch && branch !== main && !merged}
      <CtxItem
        disabled={repo.busy}
        shortcut={kb.chordFor('rebase-onto')}
        onclick={act(rebaseOntoMain)}>Rebase onto {main}…</CtxItem
      >
    {/if}
  {/if}
  {#if hasRemote}
    <CtxSep />
    <CtxItem
      disabled={repo.busy}
      shortcut={kb.chordFor('fetch')}
      onclick={act(() => repo.fetch(remote))}>Fetch {remote}</CtxItem
    >
    <CtxItem
      disabled={repo.busy || !branch || !status?.upstream}
      shortcut={kb.chordFor('pull')}
      onclick={act(() => repo.pull(remote))}>Pull{behind > 0 ? ` (${behind})` : ''}</CtxItem
    >
    <CtxItem
      disabled={repo.busy || !branch || (!!status?.upstream && ahead === 0)}
      shortcut={kb.chordFor('push')}
      onclick={act(() => repo.push(remote))}
      >{status?.upstream
        ? `Push${ahead > 0 ? ` (${ahead})` : ''}`
        : status?.upstreamGone
          ? 'Push again'
          : 'Publish branch'}</CtxItem
    >
    {#if branch && status?.upstream}
      <CtxItem
        disabled={repo.busy}
        shortcut={kb.chordFor('force-push')}
        onclick={act(() => repo.requestForcePush())}>Force push…</CtxItem
      >
    {/if}
  {/if}
  {#if prUrl}
    <CtxItem
      shortcut={kb.chordFor('open-pull-request')}
      onclick={act(() => {
        // Signed in to the forge: open it here; else on its web page.
        if (
          !repo.openNewPr(
            branch,
            repo.remoteOverview?.base ?? main,
            status?.upstream?.split('/')[0],
          )
        )
          openExternal(prUrl!);
      })}>Open pull request…</CtxItem
    >
  {/if}
  <CtxSep />
  <CtxItem
    disabled={repo.view === 'branches'}
    shortcut={kb.chordFor('show-branches')}
    onclick={act(() => repo.setView('branches'))}>Show in Branches</CtxItem
  >
</ContextMenu>

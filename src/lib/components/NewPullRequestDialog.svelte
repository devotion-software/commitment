<!--
  NewPullRequestDialog — open a pull request (merge request on GitLab) here,
  instead of on the forge's web page: the branch into its target, a title and
  description filled in from the branch's commits, and Draft. A branch the
  remote doesn't have yet (or is behind on) is pushed first.
-->
<script lang="ts">
  import { describeError } from '$lib/errors';
  import Modal from '$lib/components/Modal.svelte';
  import Select from '$lib/components/ui/Select.svelte';
  import Checkbox from '$lib/components/ui/Checkbox.svelte';
  import Spinner from '$lib/components/ui/Spinner.svelte';
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import type { CommitInfo } from '$lib/types';
  import { compareBranches } from '$lib/commands/git';
  import { forgeFromUrl, newPullRequestUrl, plural } from '$lib/util/wording';
  import { openExternal } from '$lib/util/os';
  import { useToast } from '$lib/stores/toast.svelte';
  import { untrack } from 'svelte';

  let { repo }: { repo: RepoStore } = $props();
  const toast = useToast();

  const req = $derived(repo.prs.newPr);
  const remoteUrl = $derived(repo.remotes.find((r) => r.name === req?.remote)?.url ?? '');
  /** GitLab calls them merge requests. */
  const noun = $derived(forgeFromUrl(remoteUrl) === 'GitLab' ? 'merge request' : 'pull request');

  let target = $state('');
  let title = $state('');
  let body = $state('');
  let draft = $state(false);
  let pushFirst = $state(true);
  let commits = $state<CommitInfo[] | null>(null);
  let creating = $state(false);
  let error = $state<string | null>(null);

  /** The branches it can go into: the remote's, by their names there. */
  const targets = $derived.by(() => {
    if (!req) return [];
    const prefix = `${req.remote}/`;
    const names = repo.branches
      .filter((b) => b.isRemote && b.shorthand.startsWith(prefix))
      .map((b) => b.shorthand.slice(prefix.length))
      .filter((n) => n !== 'HEAD' && n !== req.source);
    if (target && !names.includes(target)) names.unshift(target);
    return [...new Set(names)].map((n) => ({ value: n, label: n }));
  });

  /** The remote hasn't got the branch, or not its latest commits. */
  const needsPush = $derived.by(() => {
    if (!req) return false;
    const local = repo.branches.find((b) => !b.isRemote && b.shorthand === req.source);
    const there = repo.branches.find(
      (b) => b.isRemote && b.shorthand === `${req.remote}/${req.source}`,
    );
    return !there || (!!local && local.targetOid !== there.targetOid);
  });
  const onRemote = $derived(
    !!req && repo.branches.some((b) => b.isRemote && b.shorthand === `${req.remote}/${req.source}`),
  );

  // A fresh dialog for each request.
  $effect(() => {
    const r = req;
    if (!r) return;
    untrack(() => {
      target = r.target;
      title = '';
      body = '';
      draft = false;
      pushFirst = true;
      error = null;
      commits = null;
      void prefill(r.source);
    });
  });
  // The commits it would bring in, as the target changes.
  $effect(() => {
    const r = req;
    const into = target;
    if (!r || !into) return;
    untrack(() => void loadCommits(r.source, r.remote, into));
  });

  /** `feature/add-login_page` → `Add login page`. */
  function fromBranchName(branch: string): string {
    const last = branch.split('/').pop() ?? branch;
    const words = last.replace(/[-_]+/g, ' ').trim();
    return words ? words[0].toUpperCase() + words.slice(1) : branch;
  }

  let titleTouched = false;
  let bodyTouched = false;
  function prefill(source: string) {
    titleTouched = false;
    bodyTouched = false;
    title = fromBranchName(source);
  }

  async function loadCommits(source: string, remote: string, into: string) {
    const ref = repo.branches.some((b) => b.isRemote && b.shorthand === `${remote}/${into}`)
      ? `${remote}/${into}`
      : into;
    try {
      const c = await compareBranches(repo.path, ref, source, true);
      if (repo.prs.newPr?.source !== source || target !== into) return;
      commits = c.aheadCommits;
      // One commit: its message; several: the branch's name and a list of them.
      const oldestFirst = [...c.aheadCommits].reverse();
      if (!titleTouched) {
        title = oldestFirst.length === 1 ? oldestFirst[0].summary : fromBranchName(source);
      }
      if (!bodyTouched) {
        body =
          oldestFirst.length === 1
            ? oldestFirst[0].body.trim()
            : oldestFirst.map((x) => `- ${x.summary}`).join('\n');
      }
    } catch {
      commits = [];
    }
  }

  const canCreate = $derived(!!req && !creating && title.trim().length > 0 && !!target);

  function close() {
    if (creating) return;
    repo.prs.newPr = null;
  }

  async function create() {
    const r = req;
    if (!r || !canCreate) return;
    creating = true;
    error = null;
    try {
      if (needsPush && pushFirst) {
        await repo.publishBranch(r.source, r.remote);
        if (repo.error) throw new Error(repo.error);
      }
      const pr = await repo.prs.createPr(title.trim(), body, r.source, target, draft);
      repo.prs.newPr = null;
      toast.addToast(`Opened ${noun} #${pr.number}: ${pr.title}`, 'success', 4000);
      void repo.prs.loadPullRequests();
      void repo.setView('prs');
    } catch (e) {
      error = describeError(e).message;
    } finally {
      creating = false;
    }
  }

  function openOnWeb() {
    const r = req;
    if (!r) return;
    const url = newPullRequestUrl(remoteUrl, r.source, target);
    if (url) void openExternal(url);
    repo.prs.newPr = null;
  }
</script>

{#if req}
  <Modal label="New {noun}" onbackdropclick={close}>
    <div class="card">
      <div class="title-bar">New {noun}</div>
      <div class="body">
        <div class="route">
          <span class="branch mono" title={req.source}>{req.source}</span>
          <span class="into">into</span>
          <Select
            aria-label="Into branch"
            options={targets}
            bind:value={target}
            searchable
            mono
            size="sm"
          />
          <span class="where">on {req.remote}</span>
        </div>
        <p class="note">
          {#if commits === null}
            Looking at the commits…
          {:else if commits.length === 0}
            {req.source} has no commits that {target} doesn't.
          {:else}
            {plural(commits.length, 'commit')} from {req.source}{commits.length === 200
              ? ' (or more)'
              : ''}.
          {/if}
        </p>

        <label class="field">
          <span class="label">Title</span>
          <!-- svelte-ignore a11y_autofocus -->
          <input
            class="input"
            autofocus
            bind:value={title}
            oninput={() => (titleTouched = true)}
            disabled={creating}
          />
        </label>
        <label class="field">
          <span class="label">Description <span class="faint">Markdown</span></span>
          <textarea
            class="input area"
            rows="7"
            bind:value={body}
            oninput={() => (bodyTouched = true)}
            disabled={creating}
          ></textarea>
        </label>

        <div class="checks">
          <label class="check">
            <Checkbox
              aria-label="Draft"
              checked={draft}
              onchange={(c) => (draft = c)}
              disabled={creating}
            />
            <span>Draft <span class="faint">· not ready for review yet</span></span>
          </label>
          {#if needsPush}
            <label class="check">
              <Checkbox
                aria-label="Push first"
                checked={pushFirst}
                onchange={(c) => (pushFirst = c)}
                disabled={creating}
              />
              <span
                >Push {req.source} to {req.remote} first
                <span class="faint"
                  >· {onRemote ? 'it has commits the remote doesn’t' : 'it isn’t there yet'}</span
                ></span
              >
            </label>
          {/if}
        </div>

        {#if error}<p class="error" role="alert">{error}</p>{/if}
      </div>
      <div class="footer">
        <button class="btn link" onclick={openOnWeb} disabled={creating}>Open on the web…</button>
        <span class="grow"></span>
        <button class="btn" onclick={close} disabled={creating}>Cancel</button>
        <button class="btn btn--primary" data-modal-confirm onclick={create} disabled={!canCreate}>
          {#if creating}<Spinner size={12} />
            {needsPush && pushFirst ? 'Pushing…' : 'Opening…'}{:else}Open {noun}{/if}
        </button>
      </div>
    </div>
  </Modal>
{/if}

<style>
  .card {
    width: 560px;
    max-width: 92vw;
    max-height: 90vh;
    display: flex;
    flex-direction: column;
    background: var(--color-bg-overlay);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-overlay);
    overflow: hidden;
  }
  .title-bar {
    padding: var(--spacing-4) var(--spacing-4) var(--spacing-3);
    font-size: var(--font-size-md);
    font-weight: var(--font-weight-semibold);
    border-bottom: 1px solid var(--color-border);
  }
  .body {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-3);
    padding: var(--spacing-4);
    overflow: auto;
  }
  .route {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--spacing-2);
    font-size: var(--font-size-sm);
  }
  .branch {
    max-width: 220px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    padding: 2px 8px;
    border-radius: var(--radius-sm);
    background: var(--color-bg-control);
  }
  .into,
  .where {
    color: var(--color-text-muted);
  }
  .mono {
    font-family: var(--font-family-mono);
  }
  .note {
    margin: 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .label {
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    color: var(--color-text-secondary);
  }
  .faint {
    font-weight: normal;
    color: var(--color-text-faint);
  }
  .input {
    width: 100%;
    box-sizing: border-box;
    padding: 6px 8px;
    border-radius: var(--radius-md);
    border: 1px solid var(--color-border-strong);
    background: var(--color-bg-primary);
    color: var(--color-text-primary);
    font-family: var(--font-family-ui);
    font-size: var(--font-size-sm);
  }
  .input:focus {
    outline: none;
    border-color: var(--color-accent);
  }
  .area {
    resize: vertical;
    min-height: 96px;
    line-height: 1.5;
  }
  .checks {
    display: flex;
    flex-direction: column;
    gap: var(--spacing-2);
  }
  .check {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    font-size: var(--font-size-sm);
  }
  .error {
    margin: 0;
    font-size: var(--font-size-sm);
    color: var(--color-danger);
    overflow-wrap: anywhere;
  }
  .footer {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: var(--spacing-3) var(--spacing-4);
    border-top: 1px solid var(--color-border);
  }
  .grow {
    flex: 1;
  }
  .btn {
    height: 28px;
    padding: 0 14px;
    border-radius: var(--radius-md);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    border: 1px solid var(--color-border);
    background: var(--color-bg-secondary);
    color: var(--color-text-secondary);
    white-space: nowrap;
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .btn:hover:not(:disabled) {
    border-color: var(--color-border-strong);
    color: var(--color-text-primary);
  }
  .btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
  .btn--primary {
    background: var(--color-accent);
    border-color: var(--color-accent);
    color: var(--color-text-on-accent);
  }
  .btn--primary:hover:not(:disabled) {
    opacity: 0.88;
    color: var(--color-text-on-accent);
  }
  .btn.link {
    border-color: transparent;
    background: none;
    padding: 0 4px;
    color: var(--color-accent-text);
  }
</style>

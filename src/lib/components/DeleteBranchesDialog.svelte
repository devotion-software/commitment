<!--
  DeleteBranchesDialog — deletes one branch, or tidies up several at once.

  One branch: says what goes and what stays, and offers to delete its copy on
  GitHub / GitLab too. Several (Branches › Clean up…): lists them, all ticked,
  each with why it's offered; untick any to keep. A teammate's branch (only on
  the remote) can only be deleted there, so its own row says so.
-->
<script lang="ts">
  import Modal from '$lib/components/Modal.svelte';
  import Checkbox from '$lib/components/ui/Checkbox.svelte';
  import type { BranchStats } from '$lib/types';
  import { plural, thisComputer } from '$lib/util/wording';

  interface Props {
    branches: BranchStats[];
    /** "GitHub", "GitLab" or "the remote". */
    forge: string;
    /** Why each branch is offered (list mode). */
    reason?: (_b: BranchStats) => string;
    title?: string;
    ondelete: (_targets: { local?: string; remote?: string }[]) => void;
    oncancel: () => void;
  }

  const { branches, forge, reason, title, ondelete, oncancel }: Props = $props();

  const single = $derived(branches.length === 1);
  const display = (b: BranchStats) =>
    b.remoteOnly ? b.name.slice(b.name.indexOf('/') + 1) : b.name;
  /** Its copy on the remote that can still be deleted, as `<remote>/<branch>`. */
  const remoteCopy = (b: BranchStats) =>
    b.remoteOnly ? b.name : b.upstream && !b.upstreamGone ? b.upstream : null;

  // svelte-ignore state_referenced_locally
  let ticked = $state(new Set(branches.map((b) => b.name)));
  let alsoRemote = $state(false);

  const chosen = $derived(branches.filter((b) => ticked.has(b.name)));
  /** Ticked local branches that still have a copy on the remote. */
  const withRemote = $derived(chosen.filter((b) => !b.remoteOnly && remoteCopy(b)));
  const onlyRemote = $derived(chosen.length > 0 && chosen.every((b) => b.remoteOnly));

  function toggle(name: string, on: boolean) {
    const next = new Set(ticked);
    if (on) next.add(name);
    else next.delete(name);
    ticked = next;
  }

  function confirm() {
    if (!chosen.length) return;
    ondelete(
      chosen.map((b) =>
        b.remoteOnly
          ? { remote: b.name }
          : { local: b.name, remote: alsoRemote ? (remoteCopy(b) ?? undefined) : undefined },
      ),
    );
  }

  const heading = $derived(
    title ??
      (single
        ? branches[0].remoteOnly
          ? `Delete ${display(branches[0])} on ${forge}?`
          : `Delete ${branches[0].name}?`
        : `Delete ${plural(branches.length, 'branch', 'branches')}?`),
  );

  function singleMessage(b: BranchStats): string {
    if (b.remoteOnly)
      return `Deletes the branch on ${forge} for everyone. Anyone who already has a copy keeps theirs.`;
    const parts = [`Deletes the branch on ${thisComputer()}.`];
    if (b.stashes) parts.push(`Its ${plural(b.stashes, 'stash', 'stashes')} are kept.`);
    return parts.join(' ');
  }

  /** Commits on `b` that aren't in its base, unless it's known to be merged. */
  const unmerged = (b: BranchStats) =>
    b.mergeState === 'merged' || b.mergeState === 'squashed' || b.mergeState === 'new'
      ? 0
      : (b.baseAhead ?? 0);
  /** Commits on a local branch that its remote copy doesn't have. */
  const unpushed = (b: BranchStats) => (!b.remoteOnly && remoteCopy(b) ? (b.ahead ?? 0) : 0);

  /** What would be lost (or only left on the remote) by deleting `b`, or null. */
  function warning(b: BranchStats): string | null {
    const n = unmerged(b);
    const base = b.base ?? 'the main branch';
    const out = b.remoteOnly ? 0 : unpushed(b);
    if (!n && !out) return null;
    const parts: string[] = [];
    if (n) parts.push(`${plural(n, 'commit')} ${n === 1 ? "isn't" : "aren't"} in ${base} yet.`);
    if (b.remoteOnly) {
      if (n) parts.push('Anyone without a copy of the branch loses them.');
    } else if (!remoteCopy(b)) {
      if (n)
        parts.push(`It isn't on ${forge} either, so they'll only be reachable from the reflog.`);
    } else if (out) {
      parts.push(
        `${plural(out, 'commit')} ${out === 1 ? "isn't" : "aren't"} pushed to ${forge}${
          alsoRemote ? ' and will be lost' : ''
        }.`,
      );
    } else if (n && alsoRemote) {
      parts.push(`Deleting it on ${forge} too leaves them only in the reflog.`);
    }
    return parts.join(' ');
  }

  const confirmText = $derived(
    !chosen.length
      ? 'Delete'
      : single
        ? onlyRemote
          ? `Delete on ${forge}`
          : 'Delete'
        : `Delete ${chosen.length}`,
  );

  function onkeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      oncancel();
    } else if (
      e.key === 'Enter' &&
      !(e.target instanceof HTMLButtonElement) &&
      !(e.target instanceof HTMLInputElement)
    ) {
      e.preventDefault();
      confirm();
    }
  }
</script>

<svelte:window {onkeydown} />

<Modal label={heading} onbackdropclick={oncancel}>
  <div class="card" class:wide={!single}>
    <div class="title">{heading}</div>
    <div class="body">
      {#if single}
        {@const warn = warning(branches[0])}
        {#if warn}
          <p class="warning" role="alert"><strong>Not merged:</strong> {warn}</p>
        {/if}
        <p class="message">{singleMessage(branches[0])}</p>
      {:else}
        <p class="message">
          Deletes them on {thisComputer()}. Untick any you want to keep. Their stashes are kept.
        </p>
        <ul class="list" aria-label="Branches to delete">
          {#each branches as b (b.name)}
            <li>
              <Checkbox
                size="sm"
                checked={ticked.has(b.name)}
                aria-label="Delete {display(b)}"
                onchange={(on) => toggle(b.name, on)}
              />
              <span class="name mono">{display(b)}</span>
              {#if reason}<span class="why">{reason(b)}</span>{/if}
              {#if warning(b)}
                <span class="warn-tag" title={warning(b)}>Not merged</span>
              {/if}
            </li>
          {/each}
        </ul>
      {/if}
      {#if withRemote.length}
        <div class="also">
          <Checkbox id="delete-also-remote" size="sm" bind:checked={alsoRemote} />
          <label for="delete-also-remote">
            {`Also delete ${single ? 'it' : withRemote.length === 1 ? display(withRemote[0]) : `these ${withRemote.length}`} on ${forge}`}
            <span class="hint">
              {single || withRemote.length === 1
                ? `(${remoteCopy(withRemote[0])}) — for everyone`
                : '— for everyone. Leave this off to delete them only here'}
            </span>
          </label>
        </div>
      {/if}
    </div>
    <div class="footer">
      <button class="btn" onclick={oncancel}>Cancel</button>
      <button class="btn danger" data-modal-confirm disabled={!chosen.length} onclick={confirm}
        >{confirmText}</button
      >
    </div>
  </div>
</Modal>

<style>
  .card {
    background: var(--color-bg-overlay);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    box-shadow: var(--shadow-overlay);
    width: 400px;
    max-width: 92vw;
    overflow: hidden;
  }
  .card.wide {
    width: 520px;
  }
  .title {
    padding: var(--spacing-4) var(--spacing-4) var(--spacing-3);
    font-size: var(--font-size-md);
    font-weight: var(--font-weight-semibold);
    color: var(--color-text-primary);
    border-bottom: 1px solid var(--color-border);
    overflow-wrap: anywhere;
  }
  .body {
    padding: var(--spacing-4);
    display: flex;
    flex-direction: column;
    gap: var(--spacing-3);
  }
  .message {
    margin: 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
    line-height: var(--line-height-normal);
  }
  .warning {
    margin: 0;
    padding: var(--spacing-2) var(--spacing-3);
    font-size: var(--font-size-sm);
    line-height: var(--line-height-normal);
    color: var(--color-text-primary);
    background: var(--color-warning-subtle);
    border: 1px solid var(--color-warning-border);
    border-radius: var(--radius-md);
  }
  .warning strong {
    color: var(--color-warning-text);
  }
  .warn-tag {
    flex: none;
    font-size: var(--font-size-xs);
    color: var(--color-warning-text);
    border: 1px solid var(--color-warning-border);
    border-radius: var(--radius-sm);
    padding: 0 var(--spacing-1);
  }
  .list {
    list-style: none;
    margin: 0;
    padding: var(--spacing-1) 0;
    max-height: 280px;
    overflow: auto;
    border: 1px solid var(--color-border);
    border-radius: var(--radius-md);
    background: var(--color-bg-secondary);
  }
  .list li {
    display: flex;
    align-items: baseline;
    gap: var(--spacing-2);
    padding: 4px var(--spacing-3);
    font-size: var(--font-size-sm);
  }
  .list li :global(.checkbox-wrapper) {
    align-self: center;
  }
  .name {
    color: var(--color-text-primary);
    white-space: normal;
    overflow-wrap: anywhere;
  }
  .why {
    margin-left: auto;
    flex-shrink: 0;
    color: var(--color-text-tertiary);
    font-size: var(--font-size-xs);
  }
  .mono {
    font-family: var(--font-family-mono);
  }
  .also {
    display: flex;
    align-items: flex-start;
    gap: var(--spacing-2);
    font-size: var(--font-size-sm);
    color: var(--color-text-primary);
  }
  .also label {
    cursor: pointer;
  }
  .also :global(.checkbox-wrapper) {
    margin-top: 2px;
  }
  .hint {
    color: var(--color-text-tertiary);
  }
  .footer {
    padding: var(--spacing-3) var(--spacing-4);
    border-top: 1px solid var(--color-border);
    display: flex;
    gap: var(--spacing-2);
    justify-content: flex-end;
  }
  .btn {
    height: 28px;
    padding: 0 14px;
    border-radius: var(--radius-md);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    font-family: var(--font-family-ui);
    cursor: pointer;
    border: 1px solid var(--color-border);
    background: var(--color-bg-secondary);
    color: var(--color-text-secondary);
    white-space: nowrap;
  }
  .btn:hover {
    border-color: var(--color-border-strong);
    color: var(--color-text-primary);
    background: var(--color-bg-hover);
  }
  .btn.danger {
    background: var(--color-danger);
    border-color: var(--color-danger);
    color: white;
  }
  .btn.danger:hover {
    opacity: 0.88;
  }
  .btn:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }
</style>

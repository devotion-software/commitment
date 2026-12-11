<!--
  SectionCard — one of the Changes view's four stacked cards (SPEC §3.1–3.2):
  a header with a collapse chevron, a count badge tinted to the section, the
  title and a muted description, and buttons on the right.

  A card with nothing to act on is collapsed and faded (unless all four are
  empty, when none is faded), and shows no buttons;
  opened, it's shown at full strength. Opening or closing it
  by hand overrides that until the next state-changing action (stage all,
  commit, push, …), which clears `repo.sectionOverrides`.
-->
<script lang="ts">
  import { reveal } from '$lib/util/motion';
  import { plural } from '$lib/util/wording';
  import type { Snippet } from 'svelte';
  import type { RepoStore, ChangesSection } from '$lib/stores/repo.svelte';

  interface Props {
    repo: RepoStore;
    id: ChangesSection;
    title: string;
    description: string;
    /** The count badge; omitted when null. */
    count?: number | null;
    /** What the count counts, for screen readers: "file" → "3 files". */
    countNoun?: string;
    tone?: 'warning' | 'accent' | 'success' | 'neutral' | 'muted';
    /** There is something to do here: open and full strength by default. */
    hasAction: boolean;
    /** Show the buttons even with nothing to act on (e.g. Fetch, which is
     *  how you find out whether there's anything to pull). */
    keepActions?: boolean;
    /** Fade the card back while it has nothing to act on. Off when every
     *  card is empty, where fading them all would just dim the page. */
    fade?: boolean;
    actions?: Snippet;
    children: Snippet;
  }

  let {
    repo,
    id,
    title,
    description,
    count = null,
    countNoun = 'file',
    tone = 'neutral',
    hasAction,
    keepActions = false,
    fade = true,
    actions,
    children,
  }: Props = $props();
  const counted = $derived(count === null ? null : plural(count, countNoun));

  const open = $derived(repo.sectionOverrides[id] ?? hasAction);

  function toggle() {
    repo.sectionOverrides = { ...repo.sectionOverrides, [id]: !open };
  }
</script>

<section
  class="card"
  class:faded={fade && !hasAction && !open}
  aria-labelledby="section-{id}-title"
>
  <header class="head" class:closed={!open}>
    <span class="heading">
      <button
        class="chev"
        aria-expanded={open}
        aria-controls="section-{id}-body"
        aria-label="Show or hide {title}{counted ? `, ${counted}` : ''}"
        onclick={toggle}
      >
        <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true" class:shut={!open}>
          <path d="M2 3.5l3 3 3-3" stroke="currentColor" stroke-width="1.5" fill="none" />
        </svg>
      </button>
      {#if count !== null}
        <span class="badge {tone}" aria-hidden="true">{count}</span>
      {/if}
      <h3 class="title {tone}" id="section-{id}-title">
        {title}
        {#if counted}<span class="sr-only">({counted})</span>{/if}
      </h3>
      <span class="desc">· {description}</span>
    </span>
    <!-- Nothing to do here: no buttons either (their commands still work). -->
    {#if actions && (hasAction || keepActions)}
      <span class="actions">{@render actions()}</span>
    {/if}
  </header>
  {#if open}
    <div class="body" id="section-{id}-body" transition:reveal>
      {@render children()}
    </div>
  {/if}
</section>

<style>
  .card {
    border: 1px solid var(--color-border-card);
    border-radius: var(--radius-xl);
    background: var(--color-bg-card);
    transition:
      background-color var(--duration-state) var(--ease-out),
      border-color var(--duration-state) var(--ease-out);
  }
  /* Nothing to act on: step back, but come forward when pointed at. The
     card's surface fades, not its text: that stays at the faint text colour
     or stronger, readable (≥ 4.5:1) in every theme. */
  .card.faded {
    background: transparent;
    border-color: var(--color-border);
  }
  .card.faded .title,
  .card.faded .desc {
    color: var(--color-text-faint);
  }
  .card.faded .badge {
    background: transparent;
    color: var(--color-text-faint);
  }
  .card.faded:hover,
  .card.faded:focus-within {
    background: var(--color-bg-card);
    border-color: var(--color-border-card);
  }

  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    flex-wrap: wrap;
    gap: var(--spacing-2);
    padding: var(--spacing-3) 18px;
    border-bottom: 1px solid var(--color-border);
  }
  .head.closed {
    border-bottom-color: transparent;
  }

  .heading {
    display: flex;
    align-items: center;
    min-width: 0;
  }

  .chev {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    margin: 0 var(--spacing-1) 0 -6px;
    border-radius: var(--radius-sm);
    color: var(--color-text-muted);
    transition: background-color var(--duration-state) var(--ease-out);
  }
  .chev:hover {
    background: var(--color-bg-hover);
  }
  .chev svg {
    transition: transform var(--duration-state) var(--ease-out);
  }
  .chev svg.shut {
    transform: rotate(-90deg);
  }

  .badge {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 22px;
    height: 20px;
    padding: 0 6px;
    margin-right: var(--spacing-2);
    border-radius: 10px;
    font-size: var(--font-size-sm);
    font-weight: 700;
    background: var(--color-bg-active);
    color: var(--color-text-primary);
  }
  .badge.warning {
    background: var(--color-warning-subtle);
    color: var(--color-warning-text);
  }
  .badge.accent {
    background: var(--color-accent-faint);
    color: var(--color-accent-text);
  }
  .badge.success {
    background: var(--color-success-subtle);
    color: var(--color-success-text);
  }

  .title {
    margin: 0;
    font-size: var(--font-size-md);
    font-weight: var(--font-weight-semibold);
    color: var(--color-text-primary);
  }
  .title.warning {
    color: var(--color-warning-text);
  }
  .title.accent {
    color: var(--color-accent-text);
  }
  .title.success {
    color: var(--color-success-text);
  }
  /* Nothing there to speak of (a branch that's only local). */
  .title.muted {
    color: var(--color-text-muted);
  }
  .desc {
    margin-left: 0.35em;
    color: var(--color-text-faint);
    font-size: var(--font-size-md);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .actions {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    flex-wrap: wrap;
  }

  /* Opening and closing unfold the body (SPEC §10): see util/motion. */

  .sr-only {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip: rect(0 0 0 0);
    white-space: nowrap;
  }
</style>

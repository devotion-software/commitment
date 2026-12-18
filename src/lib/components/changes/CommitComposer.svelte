<!--
  CommitComposer — the commit box at the foot of the Staged card (SPEC §3.5),
  built to fit a narrow column:

  1. One message field: the summary on the first line (with a 72-character
     counter) and, below a hairline, the description. ⏎ in the summary opens /
     moves to the description; ⌘⏎ commits from either.
  2. A footer row: who the commit is by (account chip → menu, ⌘U), add a
     co-author, and Commit N files.

  A mismatch warning (account vs the repo's remote) and the secret-scan
  findings appear between the two.
-->
<script lang="ts">
  import { anchoredMenu } from '$lib/actions/anchoredMenu';
  import { fuzzyFilter } from '$lib/util/fuzzy';
  import { reveal, pop } from '$lib/util/motion';
  import type { RepoStore } from '$lib/stores/repo.svelte';
  import type { Account, Contributor } from '$lib/types';
  import { getCommitDraft, setCommitDraft } from '$lib/stores/commitDrafts';
  import { useAccounts } from '$lib/stores/accounts.svelte';
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import { usePreferences } from '$lib/stores/preferences.svelte';
  import Select from '$lib/components/ui/Select.svelte';
  import { COMMIT_TYPES, parseConventional, withPart } from '$lib/util/conventional';
  import {
    commitTemplate,
    contributors as loadContributors,
    getCommit,
    type CommitAuthor,
  } from '$lib/commands/git';
  import Kbd from '$lib/components/ui/Kbd.svelte';
  import { plural } from '$lib/util/wording';
  import { shortRemote } from '$lib/util/projectFormat';
  import { onMount, tick, untrack } from 'svelte';

  interface Props {
    repo: RepoStore;
    /** Open Settings › Accounts. */
    onManageAccounts?: () => void;
    /** Esc, or after committing: back to the file lists. */
    onBackToFiles?: () => void;
    /** Tab out of the message: on to the next panel. */
    onTabOut?: () => void;
  }

  let { repo, onManageAccounts, onBackToFiles, onTabOut }: Props = $props();

  const accounts = useAccounts();
  const kb = useKeybindings();
  onMount(() => accounts.load());

  /** The summary's soft limit: past it the counter warns (never blocks). */
  const SUMMARY_LIMIT = 72;

  // ── The message: summary + blank line + description ────────────────────────
  // The draft is saved per repository as the whole message, so it survives
  // switching views, branches or projects, and restarts.

  let summary = $state('');
  let description = $state('');
  let descOpen = $state(false);
  /** Amend: replace the latest commit (see below). */
  let amending = $state(false);
  /** The commit being amended. */
  let amendOid = $state<string | null>(null);
  /** What the box held before Amend filled it. */
  let beforeAmend: { summary: string; description: string } | null = null;
  /** The message commit.template filled the box with (null: none). */
  let template = $state<string | null>(null);
  let draftPath: string | null = null;
  let draftVersion = -1;

  /** The commit message these fields make. */
  const message = $derived(
    description.trim() ? `${summary.trim()}\n\n${description.trimEnd()}` : summary.trim(),
  );

  $effect.pre(() => {
    const path = repo.path;
    const version = repo.draftVersion;
    if (path === draftPath && version === draftVersion) return;
    if (path !== draftPath) {
      amending = false;
      amendOid = null;
      beforeAmend = null;
    }
    draftPath = path;
    draftVersion = version;
    const draft = getCommitDraft(path);
    const nl = draft.indexOf('\n');
    summary = nl < 0 ? draft : draft.slice(0, nl);
    description = nl < 0 ? '' : draft.slice(nl + 1).replace(/^\n+/, '');
    descOpen = description.length > 0;
    template = null;
    if (!draft.trim()) void startFromTemplate();
  });
  $effect(() => {
    const text = description ? `${summary}\n\n${description}` : summary;
    if (draftPath) setCommitDraft(draftPath, text);
  });

  // ── commit.template ────────────────────────────────────────────────────────
  // An empty box starts from git's commit template, as `git commit` does; a
  // message left exactly as the template is not a message (git refuses it).

  async function startFromTemplate() {
    const path = repo.path;
    let text: string | null = null;
    try {
      text = await commitTemplate(path);
    } catch {
      return; // no template to start from
    }
    if (repo.path !== path || amending || summary || description) return;
    if (!text) return;
    fill(text);
    template = message;
  }
  const untouchedTemplate = $derived(template !== null && message === template);

  // ── Conventional Commits: type(scope): subject ─────────────────────────────
  const prefs = usePreferences();
  const conventional = $derived(parseConventional(summary));
  const showConventional = $derived(prefs.current.conventionalCommits || !!conventional);
  const subjectLength = $derived(conventional ? conventional.subject.length : summary.length);

  let summaryEl = $state<HTMLInputElement>();
  let descEl = $state<HTMLTextAreaElement>();

  async function openDescription(focus: boolean) {
    descOpen = true;
    if (!focus) return;
    await tick();
    descEl?.focus();
  }

  const staged = $derived(repo.status?.staged ?? []);

  // ── Amend ──────────────────────────────────────────────────────────────────
  // Replace the latest commit instead of adding one: its message is put in
  // the box (what was being written comes back when Amend is turned off).

  /** It's already pushed: amending means a force push. */
  const amendPushed = $derived(
    amending && amendOid !== null && !repo.unpushed.some((c) => c.oid === amendOid),
  );

  function fill(text: string) {
    const nl = text.indexOf('\n');
    summary = nl < 0 ? text : text.slice(0, nl);
    description =
      nl < 0
        ? ''
        : text
            .slice(nl + 1)
            .replace(/^\n+/, '')
            .trimEnd();
    descOpen = description.length > 0;
  }

  async function setAmending(on: boolean) {
    if (on === amending) return;
    if (!on) {
      amending = false;
      amendOid = null;
      if (beforeAmend) ({ summary, description } = beforeAmend);
      descOpen = description.length > 0;
      beforeAmend = null;
      return;
    }
    const path = repo.path;
    try {
      const head = await getCommit(path, 'HEAD');
      if (repo.path !== path) return;
      beforeAmend = { summary, description };
      amending = true;
      amendOid = head.oid;
      fill(head.body.trim() ? `${head.summary}\n\n${head.body}` : head.summary);
    } catch {
      repo.fail({ code: 'REFUSED', message: 'There’s no commit to amend yet.' });
    }
  }

  async function doCommit(force = false, verify = true) {
    if (!canCommit && !force) return;
    if (amending) {
      if (await repo.amend(message, author, force, verify)) {
        amending = false;
        amendOid = null;
        beforeAmend = null;
        summary = '';
        description = '';
        descOpen = false;
        void startFromTemplate();
        await tick();
        onBackToFiles?.();
      }
      return;
    }
    const committed = await repo.commit(message, force, author, verify);
    if (committed) {
      summary = '';
      description = '';
      descOpen = false;
      void startFromTemplate();
      await tick();
      onBackToFiles?.();
    }
  }

  // ⌘⏎ / ⌘⇧⏎ from elsewhere in Changes (or the menu): commit if there's a
  // summary, else put the cursor in it. ⌘⇧⏎ stages every change first.
  $effect(() =>
    repo.requests.on('commit', async (mode) => {
      if (mode === 'all') {
        const unstaged = repo.status?.unstaged ?? [];
        if (unstaged.length) await repo.stageAll(unstaged.map((e) => e.path));
      }
      if (summary.trim() && (repo.status?.staged.length ?? 0) > 0) await doCommit();
      else summaryEl?.focus();
    }),
  );

  /** Put the cursor in the summary (Tab from the file lists). False when the
   *  message box isn't showing. */
  export function focusSummary(): boolean {
    if (!summaryEl) return false;
    summaryEl.focus();
    return true;
  }

  function onFieldKeydown(e: KeyboardEvent, field: 'summary' | 'description') {
    const tabOnly = e.key === 'Tab' && !e.metaKey && !e.ctrlKey && !e.altKey;
    if (tabOnly && e.shiftKey && field === 'summary' && onBackToFiles) {
      // ⇧Tab: back to the file list it was reached from.
      e.preventDefault();
      onBackToFiles();
    } else if (tabOnly && !e.shiftKey && onTabOut && (field === 'description' || !descOpen)) {
      // Tab from the message's last field: on to the next panel, as Tab does
      // from the file lists.
      e.preventDefault();
      onTabOut();
    } else if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
      e.preventDefault();
      void doCommit();
    } else if (e.key === 'Escape') {
      // Step back out of the message to the file list (the draft is kept).
      e.preventDefault();
      onBackToFiles?.();
    } else if (field === 'summary' && e.key === 'Enter' && !e.shiftKey) {
      e.preventDefault();
      void openDescription(true);
    }
  }

  // ── Who the commit is by ───────────────────────────────────────────────────
  // A linked account with an email, or the repo's git-config identity.

  /** Accounts that carry an email can serve as a git commit identity. */
  const authorAccounts = $derived(accounts.accounts.filter((a) => a.email));
  const chosen = $derived(authorAccounts.find((a) => a.id === repo.commitAuthorId) ?? null);
  const author = $derived<CommitAuthor | null>(
    chosen && chosen.email
      ? { name: chosen.displayName || chosen.username, email: chosen.email }
      : null,
  );

  const PROVIDERS: Record<string, string> = {
    github: 'GitHub',
    gitlab: 'GitLab',
    bitbucket: 'Bitbucket',
  };
  const accountName = (a: Account) => a.displayName || a.username;
  const accountKind = (a: Account) => PROVIDERS[a.provider] ?? a.host;
  /** An account's host without scheme or port ("http://git.corp:8080" →
   *  "git.corp"), to compare with the remote's. */
  const hostName = (h: string) =>
    h
      .replace(/^[a-z]+:\/\//i, '')
      .split(/[/:]/)[0]
      .toLowerCase();
  /** The account type the user gave it ("Work"), else the forge's name. */
  const accountType = (a: Account) => a.label || accountKind(a);

  /** No account chosen and git has no name/email: ask before any commit,
   *  rather than make one under a made-up name. */
  const needsIdentity = $derived(!chosen && repo.identityChecked && !repo.identity);
  let idName = $state('');
  let idEmail = $state('');
  let idGlobal = $state(true);
  const canSaveIdentity = $derived(
    idName.trim().length > 0 && idEmail.trim().includes('@') && !repo.busy,
  );
  const canCommit = $derived(
    (staged.length > 0 || amending) &&
      summary.trim().length > 0 &&
      !untouchedTemplate &&
      !repo.busy &&
      !needsIdentity,
  );

  async function saveIdentity(e?: Event) {
    e?.preventDefault();
    if (!canSaveIdentity) return;
    await repo.setIdentity(idName, idEmail, idGlobal);
  }

  /** Who's shown on the chip: the chosen account, else git config. */
  const who = $derived(
    chosen
      ? { name: accountName(chosen), email: chosen.email ?? '', kind: accountType(chosen) }
      : {
          name: repo.identity?.name ?? 'No name set',
          email: repo.identity?.email ?? 'Set user.email in git config',
          kind: 'git config',
        },
  );

  const signed = $derived(!!repo.signing?.signCommits);
  const signingText = $derived(
    signed ? `Signed with ${repo.signing?.format === 'ssh' ? 'SSH' : 'GPG'} key` : 'Not signed',
  );

  function initials(name: string): string {
    const parts = name.trim().split(/\s+/).filter(Boolean);
    const letters = parts.length > 1 ? parts[0][0] + parts[parts.length - 1][0] : name.slice(0, 2);
    return letters.toUpperCase();
  }

  /** A stable avatar colour per email, from the theme's accent-ish tokens. */
  const AVATAR_COLOURS = [
    'var(--color-accent)',
    'var(--color-warning)',
    'var(--color-success)',
    'var(--color-info)',
    'var(--color-danger)',
  ];
  function avatarColour(seed: string): string {
    let h = 0;
    for (const ch of seed) h = (h * 31 + ch.charCodeAt(0)) | 0;
    return AVATAR_COLOURS[Math.abs(h) % AVATAR_COLOURS.length];
  }

  const chipTitle = $derived.by(() => {
    const k = kb.chordFor('pick-commit-account');
    const keys = k ? ` (${k.replace('Mod+', '⌘').replace(/\+/g, '').toUpperCase()})` : '';
    const where = chosen ? ` · ${accountKind(chosen)} ${orgFor(chosen)}` : '';
    return `Commit as ${who.name} <${who.email}> · ${who.kind}${where} · ${signingText}${keys}`;
  });

  // The menu: git config first, then each linked account; 1–9 pick.
  type Choice = { id: string | null; name: string; email: string; detail: string };
  const choices = $derived<Choice[]>([
    {
      id: null,
      name: repo.identity?.name ?? 'Git config',
      email: repo.identity?.email ?? '',
      detail: `From git config · ${signingText}`,
    },
    ...authorAccounts.map((a) => ({
      id: a.id,
      name: accountName(a),
      email: a.email ?? '',
      detail: `${a.label ? `${a.label} · ` : ''}${accountKind(a)} ${orgFor(a)} · ${signingText}`,
    })),
  ]);

  let menuEl = $state<HTMLDivElement>();
  let chipEl = $state<HTMLButtonElement>();

  function pick(id: string | null) {
    repo.setCommitAuthor(id);
    repo.accountMenuOpen = false;
    chipEl?.focus();
  }

  // Focus the menu's current row when it opens (by click or ⌘U).
  $effect(() => {
    if (!repo.accountMenuOpen) return;
    void tick().then(() => {
      const current = menuEl?.querySelector<HTMLElement>('[aria-checked="true"]');
      (current ?? menuEl?.querySelector<HTMLElement>('[role="menuitemradio"]'))?.focus();
    });
  });

  function onMenuKeydown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.preventDefault();
      e.stopPropagation();
      repo.accountMenuOpen = false;
      chipEl?.focus();
      return;
    }
    const n = Number(e.key);
    if (Number.isInteger(n) && n >= 1 && n <= Math.min(9, choices.length)) {
      e.preventDefault();
      pick(choices[n - 1].id);
      return;
    }
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      const items = [...(menuEl?.querySelectorAll<HTMLElement>('[role^="menuitem"]') ?? [])];
      const i = items.indexOf(document.activeElement as HTMLElement);
      const next = items[(i + (e.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length];
      next?.focus();
    }
  }

  // Close a popover on a click outside it.
  function closeOnOutside(node: HTMLElement, close: () => void) {
    const onDown = (e: PointerEvent) => {
      if (!node.contains(e.target as Node)) close();
    };
    window.addEventListener('pointerdown', onDown, true);
    return { destroy: () => window.removeEventListener('pointerdown', onDown, true) };
  }

  // ── Mismatch: the account's host isn't where this repo lives ───────────────
  const remote = $derived.by(() => {
    const name = repo.status?.upstream?.split('/')[0];
    return (
      repo.remotes.find((r) => r.name === name) ??
      repo.remotes.find((r) => r.name === 'origin') ??
      repo.remotes[0] ??
      null
    );
  });
  const remoteShort = $derived(remote ? shortRemote(remote.url) : '');
  /** Where the repo lives: host and owner (the org or user in the URL). */
  const repoHost = $derived(remoteShort.split('/')[0]?.toLowerCase() ?? '');
  const repoOwner = $derived(remoteShort.split('/')[1] ?? '');
  // Organisations decide whether commits link to the account's profile there.
  $effect(() => {
    const a = chosen;
    if (a) untrack(() => void accounts.loadOrgs(a.id));
  });
  // …and for every account once the menu opens, for its "Host org" detail.
  $effect(() => {
    if (!repo.accountMenuOpen) return;
    const list = authorAccounts;
    untrack(() => list.forEach((x) => void accounts.loadOrgs(x.id)));
  });
  /** Is the account on the repo's host and the owner itself or a member of it?
   *  When its organisations couldn't be listed, the host alone decides. */
  function linkedHere(a: Account): boolean {
    if (!repoHost || hostName(a.host) !== repoHost) return false;
    const owner = repoOwner.toLowerCase();
    if (!owner || a.username.toLowerCase() === owner) return true;
    const orgs = accounts.orgs[a.id];
    return orgs == null ? true : orgs.includes(owner);
  }
  /** "acme" when the account belongs to the repo's owner, else its own login. */
  const orgFor = (a: Account) => (linkedHere(a) && repoOwner ? repoOwner : a.username);
  const mismatch = $derived(!!chosen && !!remoteShort && !linkedHere(chosen));
  const ownerName = $derived(repoOwner ? repoOwner[0].toUpperCase() + repoOwner.slice(1) : '');

  // ── Co-authors ─────────────────────────────────────────────────────────────
  let coOpen = $state(false);
  let coButtonEl = $state<HTMLButtonElement>();
  let coFilter = $state('');
  let people = $state<Contributor[]>([]);

  async function openCoAuthors() {
    coOpen = !coOpen;
    if (!coOpen) return;
    coFilter = '';
    people = await loadContributors(repo.path).catch(() => []);
  }

  const coChoices = $derived(
    fuzzyFilter(
      people.filter((p) => p.email.toLowerCase() !== who.email.toLowerCase()),
      coFilter,
      (p) => `${p.name} ${p.email}`,
    ).slice(0, 8),
  );

  /** Add a `Co-authored-by:` trailer to the end of the description. */
  async function addCoAuthor(p: Contributor) {
    const trailer = `Co-authored-by: ${p.name} <${p.email}>`;
    if (!description.includes(trailer)) {
      const body = description.trimEnd();
      const sep = !body ? '' : /\nCo-authored-by: [^\n]*$/.test(`\n${body}`) ? '\n' : '\n\n';
      description = `${body}${sep}${trailer}`;
    }
    coOpen = false;
    await openDescription(false);
  }

  // ── Secret-scan findings ───────────────────────────────────────────────────
  const confidenceOrder: Record<string, number> = { high: 0, medium: 1, low: 2 };
  const sortedFindings = $derived(
    [...repo.secretFindings].sort(
      (a, b) => confidenceOrder[a.confidence] - confidenceOrder[b.confidence],
    ),
  );
  const findingFiles = $derived([...new Set(sortedFindings.map((f) => f.file))]);

  async function unstageFlagged(file: string) {
    await repo.unstage(file);
    repo.secretFindings = repo.secretFindings.filter((f) => f.file !== file);
  }
</script>

<div class="composer">
  <!-- 1. The message field -->
  <div class="msgbox">
    {#if showConventional}
      <div class="conventional-row">
        <Select
          aria-label="Commit type"
          size="sm"
          value={conventional?.type ?? ''}
          options={[
            { value: '', label: 'Type…' },
            ...COMMIT_TYPES.map((t) => ({ value: t.type, label: `${t.type}: ${t.hint}` })),
          ]}
          onchange={(v) => (summary = withPart(summary, { type: v }))}
        />
        <input
          class="scope"
          aria-label="Commit scope"
          placeholder="scope (optional)"
          autocomplete="off"
          spellcheck="false"
          disabled={!conventional}
          value={conventional?.scope ?? ''}
          oninput={(e) => (summary = withPart(summary, { scope: e.currentTarget.value }))}
        />
        <label class="breaking" title="A breaking change: adds ! after the type">
          <input
            type="checkbox"
            disabled={!conventional}
            checked={conventional?.breaking ?? false}
            onchange={(e) => (summary = withPart(summary, { breaking: e.currentTarget.checked }))}
          />
          Breaking
        </label>
      </div>
      <div class="hairline"></div>
    {/if}
    <div class="summary-row">
      <input
        bind:this={summaryEl}
        bind:value={summary}
        class="summary"
        aria-label="Commit summary"
        placeholder="Summary (required)"
        data-commit-message
        autocomplete="off"
        spellcheck="true"
        onkeydown={(e) => onFieldKeydown(e, 'summary')}
      />
      <span
        class="counter"
        class:over={summary.length > SUMMARY_LIMIT}
        title={conventional
          ? `The subject is ${subjectLength} characters; keep the whole line under ${SUMMARY_LIMIT} so it reads well everywhere`
          : `Keep the summary under ${SUMMARY_LIMIT} characters so it reads well everywhere`}
        >{summary.length} / {SUMMARY_LIMIT}</span
      >
      <button
        class="icon-btn"
        aria-label={descOpen ? 'Hide description' : 'Show description'}
        title={descOpen ? 'Hide description' : 'Add a description (or press ⏎ in the summary)'}
        onclick={() => (descOpen ? (descOpen = false) : openDescription(true))}
      >
        <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
          <path
            d={descOpen ? 'M2 6.5l3-3 3 3' : 'M2 3.5l3 3 3-3'}
            stroke="currentColor"
            stroke-width="1.5"
            fill="none"
          />
        </svg>
      </button>
    </div>
    {#if descOpen}
      <div class="hairline"></div>
      <textarea
        transition:reveal
        bind:this={descEl}
        bind:value={description}
        class="description"
        aria-label="Commit description"
        placeholder="Description: why is this change needed? (optional)"
        onkeydown={(e) => onFieldKeydown(e, 'description')}
      ></textarea>
    {/if}
  </div>

  <!-- Warnings: amending a pushed commit, account mismatch, then secret-scan findings -->
  {#if amendPushed}
    <div class="warn" role="note" transition:reveal>
      ⚠ This commit is already pushed. Amending rewrites it, so the branch will need a force push,
      and anyone who has it will see history change.
    </div>
  {/if}
  {#if mismatch && chosen}
    <div class="warn" role="note" transition:reveal>
      ⚠ This repo's remote is {repoHost}/{repoOwner}.
      {#if hostName(chosen.host) !== repoHost}
        Commits from {chosen.email} won't be linked to an account on {repoHost}.
      {:else}
        Commits from {chosen.email} won't be linked to your {ownerName} profile.
      {/if}
    </div>
  {/if}
  {#if repo.hookFailure}
    {@const failure = repo.hookFailure}
    <div class="warn hook" role="alert" transition:reveal>
      <div class="warn-head">
        <strong
          >{failure.message}
          {amending ? 'The last commit was left as it was.' : 'Nothing was committed.'}</strong
        >
        <button class="link" onclick={() => (repo.hookFailure = null)}>Dismiss</button>
      </div>
      {#if failure.output}
        <pre
          class="hook-output"
          aria-label="What the {failure.hook} hook printed">{failure.output}</pre>
      {/if}
      <div class="warn-actions">
        <button class="small-btn" disabled={repo.busy || !canCommit} onclick={() => doCommit()}
          >Try again</button
        >
        <button
          class="small-btn danger"
          disabled={repo.busy}
          title="{amending
            ? 'Amend'
            : 'Commit'} without running the pre-commit and commit-msg hooks (--no-verify)"
          onclick={() => doCommit(true, false)}
          >{amending ? 'Amend' : 'Commit'} anyway, skipping hooks</button
        >
      </div>
    </div>
  {/if}

  {#if sortedFindings.length > 0}
    <div class="warn secrets" role="alert" transition:reveal>
      <div class="warn-head">
        <strong>
          ⚠ {plural(sortedFindings.length, 'possible secret')} in the staged changes
        </strong>
        <button class="link" onclick={() => repo.dismissSecretFindings()}>Dismiss</button>
      </div>
      <ul class="findings">
        {#each sortedFindings as f (f.file + f.line + f.ruleId + f.snippet)}
          <li>
            <span class="conf {f.confidence}">{f.confidence}</span>
            <span class="mono">{f.file}:{f.line}</span>
            <span class="rule">{f.ruleName}</span>
          </li>
        {/each}
      </ul>
      <div class="warn-actions">
        {#each findingFiles as file (file)}
          <button class="small-btn" disabled={repo.busy} onclick={() => unstageFlagged(file)}
            >Unstage {file.split('/').pop()}</button
          >
        {/each}
        <button class="small-btn danger" disabled={repo.busy} onclick={() => doCommit(true)}
          >Commit anyway</button
        >
      </div>
    </div>
  {/if}

  {#if needsIdentity}
    <form class="warn identity" aria-label="Who you commit as" onsubmit={saveIdentity}>
      <div class="warn-head">
        <strong>Git doesn't know who you are yet.</strong>
        {#if authorAccounts.length > 0}
          <button type="button" class="link" onclick={() => (repo.accountMenuOpen = true)}
            >Commit as a linked account…</button
          >
        {/if}
      </div>
      <p class="identity-why">Commits carry a name and email. Set yours to commit.</p>
      <div class="identity-fields">
        <input
          class="identity-input"
          aria-label="Name"
          placeholder="Name"
          autocomplete="name"
          bind:value={idName}
        />
        <input
          class="identity-input"
          aria-label="Email"
          placeholder="Email"
          type="email"
          autocomplete="email"
          bind:value={idEmail}
        />
      </div>
      <div class="warn-actions">
        <label class="identity-global">
          <input type="checkbox" bind:checked={idGlobal} /> For every repository
        </label>
        <span class="grow"></span>
        <button class="small-btn" type="submit" disabled={!canSaveIdentity}>Save</button>
      </div>
    </form>
  {/if}

  <!-- 2. Footer: who, co-author, Commit -->
  <div class="footer">
    <div class="pop-anchor">
      <button
        bind:this={chipEl}
        class="chip"
        aria-haspopup="menu"
        aria-expanded={repo.accountMenuOpen}
        title={chipTitle}
        onclick={() => (repo.accountMenuOpen = !repo.accountMenuOpen)}
      >
        <span class="avatar" style:background={avatarColour(who.email)} aria-hidden="true"
          >{initials(who.name)}</span
        >
        <span class="who">
          <span class="who-name">{who.name} <span class="who-kind">· {who.kind}</span></span>
          <span class="who-email">{who.email}</span>
        </span>
        <span class="lock" class:signed aria-label={signingText}>
          <svg width="12" height="12" viewBox="0 0 12 12" aria-hidden="true">
            <rect x="2" y="5.5" width="8" height="5.5" rx="1.2" fill="currentColor" />
            <path
              d="M4 5.5V4a2 2 0 0 1 4 0v1.5"
              stroke="currentColor"
              stroke-width="1.3"
              fill="none"
            />
          </svg>
        </span>
        <svg class="chev" width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
          <path d="M2 6.5l3-3 3 3" stroke="currentColor" stroke-width="1.5" fill="none" />
        </svg>
      </button>

      {#if repo.accountMenuOpen}
        <div
          class="menu"
          out:pop
          role="menu"
          tabindex="-1"
          aria-label="Commit as"
          bind:this={menuEl}
          onkeydown={onMenuKeydown}
          use:anchoredMenu={{ anchor: chipEl, preferUp: true }}
          use:closeOnOutside={() => (repo.accountMenuOpen = false)}
        >
          <div class="menu-head">Commit as…</div>
          {#each choices as c, i (c.id ?? 'git-config')}
            {@const current = c.id === (chosen?.id ?? null)}
            <button
              class="menu-row"
              class:current
              role="menuitemradio"
              aria-checked={current}
              onclick={() => pick(c.id)}
            >
              <span class="avatar sm" style:background={avatarColour(c.email)} aria-hidden="true"
                >{initials(c.name)}</span
              >
              <span class="row-text">
                <span>{c.name} <span class="faint">{c.email}</span></span>
                <span class="row-detail">{c.detail}</span>
              </span>
              <span class="check" aria-hidden="true">{current ? '✓' : ''}</span>
              {#if i < 9}<Kbd single chord={String(i + 1)} />{/if}
            </button>
          {/each}
          <div class="menu-sep"></div>
          <button
            class="menu-row plain"
            role="menuitemcheckbox"
            aria-checked={repo.rememberAuthor}
            onclick={() => repo.setRememberAuthor(!repo.rememberAuthor)}
          >
            <span class="tick" class:on={repo.rememberAuthor} aria-hidden="true">✓</span>
            Remember for {repo.path.split('/').pop()}
          </button>
          <button
            class="menu-row plain"
            role="menuitem"
            onclick={() => {
              repo.accountMenuOpen = false;
              onManageAccounts?.();
            }}
          >
            <span class="grow">Manage accounts…</span>
            <Kbd single chord={kb.chordFor('open-settings')} />
          </button>
        </div>
      {/if}
    </div>

    <div class="pop-anchor fixed">
      <button
        bind:this={coButtonEl}
        class="square"
        aria-label="Add co-author"
        title="Add co-author"
        aria-expanded={coOpen}
        onclick={openCoAuthors}
      >
        <svg width="16" height="16" viewBox="0 0 16 16" aria-hidden="true">
          <circle cx="6" cy="5" r="2.6" stroke="currentColor" stroke-width="1.4" fill="none" />
          <path
            d="M1.5 13.5c.6-2.6 2.4-4 4.5-4s3.9 1.4 4.5 4"
            stroke="currentColor"
            stroke-width="1.4"
            fill="none"
          />
          <path d="M12.5 5v5M10 7.5h5" stroke="currentColor" stroke-width="1.4" />
        </svg>
      </button>
      {#if coOpen}
        <div
          class="menu co"
          role="dialog"
          aria-label="Add co-author"
          use:anchoredMenu={{ anchor: coButtonEl, preferUp: true }}
          use:closeOnOutside={() => (coOpen = false)}
        >
          <!-- svelte-ignore a11y_autofocus -->
          <input
            class="co-filter"
            placeholder="Find a contributor"
            aria-label="Find a contributor"
            autofocus
            bind:value={coFilter}
            onkeydown={(e) => {
              if (e.key === 'Escape') {
                e.preventDefault();
                e.stopPropagation();
                coOpen = false;
              } else if (e.key === 'Enter' && coChoices[0]) {
                e.preventDefault();
                void addCoAuthor(coChoices[0]);
              }
            }}
          />
          {#each coChoices as p (p.email)}
            <button class="menu-row" onclick={() => addCoAuthor(p)}>
              <span class="avatar sm" style:background={avatarColour(p.email)} aria-hidden="true"
                >{initials(p.name)}</span
              >
              <span class="row-text">
                <span>{p.name}</span>
                <span class="row-detail">{p.email} · {plural(p.commits, 'commit')}</span>
              </span>
            </button>
          {:else}
            <p class="menu-empty">No other contributors found.</p>
          {/each}
        </div>
      {/if}
    </div>

    <span class="grow"></span>

    <label class="amend" title="Replace the latest commit instead of adding a new one">
      <input
        type="checkbox"
        checked={amending}
        disabled={repo.busy}
        onchange={(e) => void setAmending(e.currentTarget.checked)}
      />
      Amend
    </label>

    <button
      class="commit"
      disabled={!canCommit}
      title={untouchedTemplate ? 'Fill in the commit template first' : undefined}
      onclick={() => doCommit()}
    >
      {#if amending}
        {staged.length ? `Amend with ${plural(staged.length, 'file')}` : 'Amend commit'}
      {:else}
        Commit {plural(staged.length, 'file')}
      {/if}
      <Kbd single chord={kb.chordFor('commit') ?? 'Mod+Enter'} />
    </button>
  </div>
</div>

<style>
  .composer {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: var(--spacing-3) 18px 14px;
    border-top: 1px solid var(--color-border);
    background: var(--color-bg-secondary);
    border-radius: 0 0 var(--radius-xl) var(--radius-xl);
  }

  /* ── Message field ── */
  .msgbox {
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-lg);
    background: var(--color-bg-tertiary);
    overflow: hidden;
    transition:
      border-color var(--duration-state) var(--ease-out),
      box-shadow var(--duration-state) var(--ease-out);
  }
  .msgbox:hover {
    border-color: var(--color-line);
  }
  .msgbox:focus-within {
    border-color: var(--color-accent-border);
    box-shadow: 0 0 0 3px var(--color-accent-faint);
  }
  .conventional-row {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding: var(--spacing-1) var(--spacing-2);
  }
  .scope {
    flex: 1;
    min-width: 0;
    padding: 2px var(--spacing-2);
    border: 1px solid var(--color-border);
    border-radius: var(--radius-sm);
    background: transparent;
    color: var(--color-text-primary);
    font-size: var(--font-size-xs);
    font-family: var(--font-mono);
  }
  .scope:disabled {
    opacity: 0.5;
  }
  .breaking {
    display: flex;
    align-items: center;
    gap: 4px;
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
    white-space: nowrap;
  }
  .summary-row {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    padding-right: var(--spacing-2);
  }
  .summary {
    flex: 1;
    min-width: 0;
    height: 40px;
    padding: 0 var(--spacing-3);
    border: 0;
    outline: none;
    background: transparent;
    color: var(--color-text-primary);
    font-size: 14px;
    font-weight: var(--font-weight-semibold);
  }
  .summary::placeholder,
  .description::placeholder {
    color: var(--color-text-faint);
    font-weight: var(--font-weight-normal);
  }
  .counter {
    font-size: var(--font-size-xs);
    color: var(--color-text-faint);
    white-space: nowrap;
  }
  .counter.over {
    color: var(--color-warning-text);
  }
  .icon-btn {
    display: flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    border-radius: var(--radius-sm);
    color: var(--color-text-faint);
  }
  .icon-btn:hover {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .hairline {
    height: 1px;
    margin: 0 var(--spacing-3);
    background: var(--color-border);
  }
  .description {
    display: block;
    width: 100%;
    min-height: 84px;
    padding: 10px var(--spacing-3);
    border: 0;
    outline: none;
    resize: vertical;
    background: transparent;
    color: var(--color-text-secondary);
    font-size: var(--font-size-md);
    line-height: 1.5;
  }

  /* ── Warnings ── */
  .warn {
    padding: 7px 10px;
    border: 1px solid var(--color-warning-border);
    border-radius: var(--radius-md);
    background: var(--color-warning-subtle);
    color: var(--color-warning-text);
    font-size: var(--font-size-sm);
  }
  .hook-output {
    margin: 6px 0;
    padding: 6px 8px;
    max-height: 160px;
    overflow: auto;
    border-radius: var(--radius-sm);
    background: var(--color-bg-secondary);
    color: var(--color-text);
    font-family: var(--font-family-mono);
    font-size: var(--font-size-xs);
    white-space: pre-wrap;
    word-break: break-word;
    user-select: text;
  }
  .warn-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--spacing-2);
  }
  .findings {
    margin: 6px 0;
    padding: 0;
    list-style: none;
    max-height: 120px;
    overflow-y: auto;
  }
  .findings li {
    display: flex;
    gap: var(--spacing-2);
    align-items: center;
    padding: 2px 0;
    font-size: var(--font-size-xs);
  }
  .conf {
    padding: 0 4px;
    border-radius: var(--radius-xs);
    font-size: 9px;
    font-weight: var(--font-weight-semibold);
    text-transform: uppercase;
    background: var(--color-bg-active);
    color: var(--color-text-muted);
  }
  .conf.high {
    background: var(--color-danger-subtle);
    color: var(--color-danger-text);
  }
  .conf.medium {
    background: var(--color-warning-subtle);
    color: var(--color-warning-text);
  }
  .rule {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--color-text-muted);
  }
  .identity-why {
    margin: 4px 0 6px;
  }
  .identity-fields {
    display: flex;
    gap: var(--spacing-2);
    margin-bottom: 6px;
  }
  .identity-input {
    flex: 1;
    min-width: 0;
    height: var(--control-height-sm);
    padding: 0 var(--spacing-2);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg-input);
    color: var(--color-text-primary);
    font-size: var(--font-size-sm);
  }
  .identity-global {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .warn-actions {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: var(--spacing-2);
  }
  .small-btn {
    height: var(--control-height-sm);
    padding: 0 var(--spacing-2);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg-control);
    color: var(--color-text-primary);
    font-size: var(--font-size-sm);
  }
  .small-btn.danger {
    border-color: var(--color-danger);
    background: var(--color-danger);
    color: var(--color-text-on-accent);
  }
  .small-btn:disabled {
    opacity: 0.5;
  }
  .link {
    color: var(--color-warning-text);
    font-size: var(--font-size-sm);
    text-decoration: underline;
  }

  /* ── Footer ── */
  .footer {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--spacing-2);
    /* Narrow panels (below) drop what can go rather than squash the controls. */
    container-type: inline-size;
  }
  .grow {
    flex: 1;
  }
  .amend {
    display: inline-flex;
    align-items: center;
    gap: var(--spacing-1);
    flex-shrink: 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
    cursor: pointer;
  }
  .pop-anchor {
    position: relative;
    min-width: 0;
  }
  .pop-anchor.fixed {
    flex-shrink: 0;
  }
  .chip,
  .square,
  .commit {
    display: inline-flex;
    align-items: center;
    height: 40px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg-control);
    color: var(--color-text-primary);
    transition:
      background-color var(--duration-state) var(--ease-out),
      transform var(--duration-state) var(--ease-out);
  }
  .chip:hover,
  .square:hover {
    background: var(--color-bg-hover);
  }
  .chip:active,
  .square:active,
  .commit:active:not(:disabled) {
    transform: scale(0.97);
  }
  .chip {
    gap: 9px;
    min-width: 0;
    max-width: 100%;
    padding: 0 10px 0 6px;
    overflow: hidden;
    text-align: left;
  }
  .avatar {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex-shrink: 0;
    width: 26px;
    height: 26px;
    border-radius: 50%;
    color: var(--color-text-on-accent);
    font-size: 10px;
    font-weight: 700;
  }
  .avatar.sm {
    width: 24px;
    height: 24px;
    font-size: 9px;
  }
  .who {
    display: flex;
    flex-direction: column;
    min-width: 0;
    line-height: 1.2;
  }
  .who-name {
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-semibold);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .who-kind {
    font-weight: var(--font-weight-medium);
    color: var(--color-text-faint);
  }
  .who-email {
    max-width: 220px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
  }
  .lock {
    display: flex;
    flex-shrink: 0;
    color: var(--color-line);
  }
  .lock.signed {
    color: var(--color-success-text);
  }
  .chev {
    flex-shrink: 0;
    color: var(--color-text-faint);
  }
  .square {
    justify-content: center;
    width: 40px;
    color: var(--color-text-secondary);
  }
  .commit {
    gap: var(--spacing-2);
    flex-shrink: 0;
    padding: 0 var(--spacing-4);
    border-color: var(--color-accent);
    background: var(--color-accent);
    color: var(--color-text-on-accent);
    font-size: var(--font-size-md);
    font-weight: var(--font-weight-semibold);
  }
  .commit:hover:not(:disabled) {
    background: var(--color-accent-hover);
    border-color: var(--color-accent-hover);
  }
  .commit:disabled {
    opacity: 0.45;
    cursor: default;
  }
  .commit :global(kbd) {
    background: var(--color-accent-press);
    border-color: var(--color-accent-press);
    color: var(--color-text-on-accent);
  }

  /* ── Menus: above the footer while they fit, never off the window
     (placed by the anchoredMenu action, which fixes them to the body) ── */
  .menu {
    position: fixed;
    z-index: 1000;
    display: flex;
    flex-direction: column;
    gap: 2px;
    width: 400px;
    max-width: calc(100vw - 48px);
    padding: 6px;
    border: 1px solid var(--color-border-kbd);
    border-radius: var(--radius-lg);
    /* Opaque even where the control colour is translucent (Glassmorphism themes). */
    background:
      linear-gradient(var(--color-bg-control), var(--color-bg-control)), var(--color-bg-opaque);
    box-shadow: var(--shadow-overlay);
    transform-origin: bottom left;
    animation: pop var(--duration-menu) var(--ease-out) both;
  }
  .menu.co {
    width: 320px;
  }
  .menu-head {
    padding: 6px var(--spacing-2) var(--spacing-1);
    font-size: var(--font-size-xs);
    font-weight: var(--font-weight-semibold);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--color-text-faint);
  }
  .menu-row {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    padding: 7px var(--spacing-2);
    border-radius: var(--radius-md);
    color: var(--color-text-primary);
    font-size: var(--font-size-md);
    text-align: left;
  }
  .menu-row:hover,
  .menu-row:focus-visible {
    background: var(--color-bg-hover);
    outline: none;
  }
  .menu-row.current {
    background: var(--color-accent-subtle);
  }
  .menu-row.plain {
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .row-text {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-width: 0;
    line-height: 1.3;
  }
  .row-text > span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .row-detail {
    font-size: var(--font-size-xs);
    color: var(--color-text-muted);
  }
  .faint {
    color: var(--color-text-faint);
  }
  .check {
    width: 16px;
    color: var(--color-accent);
    font-weight: 700;
  }
  .tick {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 14px;
    height: 14px;
    border: 1.5px solid var(--color-line);
    border-radius: var(--radius-sm);
    color: transparent;
    font-size: 10px;
    font-weight: 700;
  }
  .tick.on {
    border-color: var(--color-accent);
    background: var(--color-accent);
    color: var(--color-text-on-accent);
  }
  .menu-sep {
    height: 1px;
    margin: var(--spacing-1) 0;
    background: var(--color-border);
  }
  .co-filter {
    height: var(--control-height);
    margin-bottom: var(--spacing-1);
    padding: 0 var(--spacing-2);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg-input);
    color: var(--color-text-primary);
  }
  .menu-empty {
    margin: 0;
    padding: var(--spacing-2);
    font-size: var(--font-size-sm);
    color: var(--color-text-faint);
  }
  .mono {
    font-family: var(--font-family-mono);
  }

  @keyframes pop {
    from {
      opacity: 0;
      transform: scale(0.96);
    }
    to {
      opacity: 1;
      transform: none;
    }
  }
  /* Narrow footers, widest first: the name goes (it stays in the chip's
     tooltip), then the shortcut, then Commit takes a row of its own. Last in
     the sheet so these win over the rules above. */
  @container (max-width: 560px) {
    .who {
      display: none;
    }
    .chip {
      padding: 0 8px 0 6px;
    }
  }
  @container (max-width: 410px) {
    .commit :global(kbd) {
      display: none;
    }
  }
  @container (max-width: 370px) {
    .commit {
      flex: 1 0 100%;
      justify-content: center;
    }
  }
</style>

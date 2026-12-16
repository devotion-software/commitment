<!--
  ProjectsHome — the Repositories page (SPEC §8). Fills the window: a filter,
  Group by (my groups / folder / none) and Sort, then groups of repository
  cards whose headers sum up what needs doing. Arrowing onto a card opens that
  repository behind the page; Enter or Open shows it.
-->
<script lang="ts">
  import { openWindow } from '$lib/commands/windows';
  import { radioGroups } from '$lib/actions/radioGroups';
  import { fuzzyMatches } from '$lib/util/fuzzy';
  import Select from '$lib/components/ui/Select.svelte';
  import { reveal } from '$lib/util/motion';
  import { useProjects } from '$lib/stores/projects.svelte';
  import { peekRepo, RepoStore } from '$lib/stores/repo.svelte';
  import type { ProjectGroup, RecentRepo } from '$lib/commands/config';
  import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';
  import ContextMenu from '$lib/components/ui/ContextMenu.svelte';
  import CtxItem from '$lib/components/ui/CtxItem.svelte';
  import CtxSep from '$lib/components/ui/CtxSep.svelte';
  import CtxSubmenuItem from '$lib/components/ui/CtxSubmenuItem.svelte';
  import Kbd from '$lib/components/ui/Kbd.svelte';
  import { useKeybindings } from '$lib/stores/keybindings.svelte';
  import { displayChord } from '$lib/keybindings/keymap';
  import RepoSettingsDialog from '$lib/components/RepoSettingsDialog.svelte';
  import { copyText, revealPath } from '$lib/util/os';
  import { tildePath } from '$lib/util/projectFormat';
  import { plural } from '$lib/util/wording';
  import ChevronIcon from '$lib/components/icons/ChevronIcon.svelte';
  import ProjectCard from '$lib/components/ProjectCard.svelte';
  import ProjectRow from '$lib/components/ProjectRow.svelte';
  import ReadmeDialog from '$lib/components/ReadmeDialog.svelte';
  import { useProjectInfo, errorText } from '$lib/stores/projectInfo.svelte';
  import { useToast } from '$lib/stores/toast.svelte';
  import { handleListKeydown, focusListItem } from '$lib/util/listNav';
  import { onMount, tick, untrack } from 'svelte';

  let {
    onOpen,
    onAddRepo,
    onNewRepo,
    onClone,
    activePath = null,
    onActivate,
    backName = null,
    onBack,
    onMyPullRequests,
  }: {
    onOpen: (_path: string) => void;
    onAddRepo: () => void;
    onNewRepo: () => void;
    onClone: () => void;
    /** The repository open behind the page. */
    activePath?: string | null;
    /** A repository was deliberately chosen (Enter / click), not just arrowed to. */
    onActivate?: () => void;
    /** Name of the repository "Back" returns to. */
    backName?: string | null;
    onBack?: () => void;
    /** Show My pull requests (every repo's). */
    onMyPullRequests?: () => void;
  } = $props();

  const projects = useProjects();
  const kb = useKeybindings();
  const projectInfo = useProjectInfo();
  const toast = useToast();

  // ── Remembered choices ─────────────────────────────────────────────────────
  type GroupBy = 'groups' | 'folder' | 'none';
  type SortBy = 'recent' | 'name' | 'custom';
  /** Cards (the default), or one line per repository. */
  type Layout = 'cards' | 'list';
  function remembered<T extends string>(key: string, fallback: T, allowed: T[]): T {
    try {
      const v = localStorage.getItem(key) as T | null;
      return v && allowed.includes(v) ? v : fallback;
    } catch {
      return fallback;
    }
  }
  function remember(key: string, value: string) {
    try {
      localStorage.setItem(key, value);
    } catch {
      // Not persisted; fine.
    }
  }
  let groupBy = $state<GroupBy>(
    remembered('repos.groupBy', 'groups', ['groups', 'folder', 'none']),
  );
  let sortBy = $state<SortBy>(remembered('repos.sort', 'recent', ['recent', 'name', 'custom']));
  let layout = $state<Layout>(remembered('repos.layout', 'cards', ['cards', 'list']));
  function setLayout(to: Layout) {
    layout = to;
    remember('repos.layout', layout);
  }
  /** ⌘L: cards ↔ list, keeping the keyboard on the same repository. */
  export async function toggleLayout() {
    const keep = sectionsEl?.contains(document.activeElement) ? navIndex : -1;
    setLayout(layout === 'cards' ? 'list' : 'cards');
    if (keep < 0) return;
    await tick();
    focusListItem(sectionsEl, keep);
  }
  let collapsed = $state<Record<string, boolean>>(
    (() => {
      try {
        return JSON.parse(localStorage.getItem('repos.collapsed') ?? '{}');
      } catch {
        return {};
      }
    })(),
  );
  function setCollapsed(key: string, value: boolean) {
    collapsed[key] = value;
    remember('repos.collapsed', JSON.stringify(collapsed));
  }

  // ── Filter ─────────────────────────────────────────────────────────────────
  let query = $state('');
  let searchEl = $state<HTMLInputElement>();
  /** The filter is fuzzy (letters in order, gaps allowed; each word on
   *  its own). */
  function matches(p: RecentRepo): boolean {
    return fuzzyMatches(`${p.name} ${p.path}`, query);
  }

  // ── Sections ───────────────────────────────────────────────────────────────
  type Section = {
    key: string;
    title: string;
    group: ProjectGroup | null;
    folder: string | null;
    projects: RecentRepo[];
  };
  /** Custom: the order you dragged them into (⌥← / ⌥→ too), per group. */
  const sorted = (list: RecentRepo[]) =>
    [...list].sort((a, b) =>
      sortBy === 'name'
        ? a.name.localeCompare(b.name)
        : sortBy === 'custom'
          ? a.sortOrder - b.sortOrder || b.lastOpened - a.lastOpened
          : b.lastOpened - a.lastOpened,
    );
  function useCustomOrder() {
    if (sortBy === 'custom') return;
    sortBy = 'custom';
    remember('repos.sort', sortBy);
  }
  const parentOf = (path: string) => path.replace(/[/\\][^/\\]+[/\\]?$/, '') || path;

  const sections = $derived.by((): Section[] => {
    const searching = query.trim() !== '';
    let out: Section[];
    if (groupBy === 'none') {
      out = [{ key: 'all', title: '', group: null, folder: null, projects: projects.projects }];
    } else if (groupBy === 'folder') {
      const byDir = new Map<string, RecentRepo[]>();
      for (const p of projects.projects) {
        const dir = parentOf(p.path);
        byDir.set(dir, [...(byDir.get(dir) ?? []), p]);
      }
      out = [...byDir.entries()]
        .sort(([a], [b]) => a.localeCompare(b))
        .map(([dir, list]) => ({
          key: `d:${dir}`,
          title: tildePath(dir),
          group: null,
          folder: dir,
          projects: list,
        }));
    } else {
      out = projects.sections.map((s) => ({
        key: s.group ? `g${s.group.id}` : 'ungrouped',
        title: s.group ? s.group.name : 'Ungrouped',
        group: s.group,
        folder: null,
        projects: s.projects,
      }));
    }
    return out
      .map((s) => ({ ...s, projects: sorted(s.projects.filter(matches)) }))
      .filter((s) => !searching || s.projects.length > 0);
  });
  /** No headers when there's nothing to group: Group by None, or no groups at all. */
  const flat = (s: Section) =>
    groupBy === 'none' || (groupBy === 'groups' && s.group === null && !projects.groups.length);
  const isOpen = (s: Section) => flat(s) || !collapsed[s.key];
  const noMatches = $derived(
    query.trim() !== '' && projects.projects.length > 0 && sections.length === 0,
  );

  /** "· 1 with uncommitted files · 1 to push" or "· all clean". */
  function summary(list: RecentRepo[]): string {
    const infos = list.map((p) => projectInfo.info[p.path]?.value).filter((i) => !!i);
    if (!infos.length) return '';
    const dirty = infos.filter((i) => i.staged + i.modified + i.untracked + i.conflicted > 0);
    const push = infos.filter((i) => i.ahead > 0).length;
    const pull = infos.filter((i) => i.behind > 0).length;
    const parts = [
      dirty.length && `${dirty.length} with uncommitted files`,
      push && `${push} to push`,
      pull && `${pull} to pull`,
    ].filter(Boolean);
    return parts.length ? parts.map((p) => `· ${p}`).join(' ') : '· all clean';
  }

  // Refresh each card's details whenever the page is shown, and pick up
  // repositories added meanwhile.
  const projectPaths = $derived(projects.projects.map((p) => p.path).join('\n'));
  $effect(() => {
    if (!projectPaths) return;
    const paths = projectPaths.split('\n');
    untrack(() => projectInfo.refreshAll(paths));
  });

  // ── Keyboard ───────────────────────────────────────────────────────────────
  let sectionsEl = $state<HTMLDivElement>();
  let navCursor = $state(-1);
  const navProjects = $derived(sections.filter(isOpen).flatMap((s) => s.projects));
  const navIndexByPath = $derived(new Map(navProjects.map((p, i) => [p.path, i])));
  const navIndexOf = (path: string) => navIndexByPath.get(path) ?? -1;
  const navIndex = $derived(
    navCursor >= 0
      ? Math.min(navCursor, Math.max(0, navProjects.length - 1))
      : Math.max(0, activePath ? navIndexOf(activePath) : 0),
  );
  const current = $derived(navProjects[navIndex] ?? null);

  // Arrowing onto a repository opens it after a short pause, so running past
  // several only opens the one you stop on.
  let openTimer: ReturnType<typeof setTimeout> | undefined;
  function openSoon(path: string) {
    clearTimeout(openTimer);
    openTimer = setTimeout(() => {
      if (path !== activePath) onOpen(path);
    }, 180);
  }
  $effect(() => () => clearTimeout(openTimer));

  function activate(path: string) {
    clearTimeout(openTimer);
    onOpen(path);
    onActivate?.();
  }
  function moveTo(i: number) {
    if (!navProjects[i]) return;
    navCursor = i;
    focusListItem(sectionsEl, i);
    openSoon(navProjects[i].path);
  }
  /** First card of the next (+1) or previous (−1) open group. */
  function jumpGroup(dir: 1 | -1) {
    const open = sections.filter(isOpen).filter((s) => s.projects.length);
    const at = open.findIndex((s) => s.projects.some((p) => p.path === current?.path));
    const target = open[at + dir];
    if (target) moveTo(navIndexOf(target.projects[0].path));
  }

  onMount(() => {
    // Arriving here, the keyboard is on the repository you're working in
    // (typing a letter still goes to the filter); with none open, on the
    // filter: type to filter, ↓ into the cards.
    void tick().then(() => {
      const at = activePath ? navIndexOf(activePath) : -1;
      const card =
        at >= 0 ? sectionsEl?.querySelector<HTMLElement>(`[data-nav-index="${at}"]`) : null;
      if (card) card.focus();
      else searchEl?.focus();
    });
  });

  /** ↑ / ↓ move like a grid: to the card above or below (the nearest across
   *  in the next row, groups included), not the previous / next one in
   *  reading order. Up from the top row goes to the filter. */
  function moveVertically(dir: 1 | -1) {
    const cards = Array.from(
      sectionsEl?.querySelectorAll<HTMLElement>('[data-nav-index]') ?? [],
    ).map((el) => ({ i: Number(el.dataset.navIndex), r: el.getBoundingClientRect() }));
    const from = cards.find((c) => c.i === navIndex);
    if (!from) return;
    // No layout to go by (cards not drawn yet): reading order.
    if (!from.r.height) {
      if (navProjects[navIndex + dir]) moveTo(navIndex + dir);
      else if (dir === -1) searchEl?.focus();
      return;
    }
    const mid = (r: DOMRect) => r.left + r.width / 2;
    // Cards in the nearest row in that direction.
    const beyond = cards.filter(
      (c) =>
        c.i !== from.i && (dir === 1 ? c.r.top >= from.r.bottom - 1 : c.r.bottom <= from.r.top + 1),
    );
    if (!beyond.length) {
      if (dir === -1) searchEl?.focus();
      return;
    }
    const rowTop =
      dir === 1 ? Math.min(...beyond.map((c) => c.r.top)) : Math.max(...beyond.map((c) => c.r.top));
    const row = beyond.filter((c) => Math.abs(c.r.top - rowTop) < 2);
    const best = row.reduce((a, b) =>
      Math.abs(mid(b.r) - mid(from.r)) < Math.abs(mid(a.r) - mid(from.r)) ? b : a,
    );
    moveTo(best.i);
  }

  async function openNewWindow(path: string) {
    try {
      await openWindow(path);
    } catch (e) {
      toast.addToast(`Couldn't open a new window: ${errorText(e)}`, 'error', 6000);
    }
  }

  function onCardsKeydown(e: KeyboardEvent) {
    if (renamingId != null || (e.target as HTMLElement).closest('input, select')) return;
    const plain = !e.metaKey && !e.ctrlKey && !e.altKey;
    const n = Number(e.key);
    if (plain && Number.isInteger(n) && n >= 1 && n <= Math.min(9, navProjects.length)) {
      e.preventDefault();
      moveTo(n - 1);
      return;
    }
    if (plain && e.key === ' ' && current) {
      e.preventDefault();
      readmeFor = current;
      return;
    }
    // ⌘⏎: open it in a window of its own.
    if ((e.metaKey || e.ctrlKey) && e.key === 'Enter' && current) {
      e.preventDefault();
      e.stopPropagation();
      void openNewWindow(current.path);
      return;
    }
    if (e.altKey && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) {
      e.preventDefault();
      jumpGroup(e.key === 'ArrowDown' ? 1 : -1);
      return;
    }
    // ⌥← / ⌥→: move the card itself one place (custom order).
    if (e.altKey && !e.metaKey && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) {
      e.preventDefault();
      if (current && groupBy === 'groups')
        void nudge(current.path, e.key === 'ArrowRight' ? 1 : -1);
      return;
    }
    if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
      e.preventDefault();
      moveTo(navIndex + (e.key === 'ArrowRight' ? 1 : -1));
      return;
    }
    if (plain && !e.shiftKey && (e.key === 'ArrowUp' || e.key === 'ArrowDown')) {
      e.preventDefault();
      moveVertically(e.key === 'ArrowDown' ? 1 : -1);
      return;
    }
    // Typing a letter goes to the filter.
    if (plain && e.key.length === 1 && /\S/.test(e.key)) {
      searchEl?.focus();
      return;
    }
    handleListKeydown(e, {
      count: navProjects.length,
      index: navIndex,
      select: moveTo,
      activate: (i) => activate(navProjects[i].path),
    });
  }

  /** Move a card one place, switching to the custom order (seeded from what's
   *  on screen, so nothing else jumps), and keep it selected. */
  async function nudge(path: string, dir: 1 | -1) {
    if (sortBy !== 'custom') {
      await seedCustomOrder();
      useCustomOrder();
    }
    if (!(await projects.moveProjectBy(path, dir))) return;
    await tick();
    const i = navIndexOf(path);
    navCursor = i;
    focusListItem(sectionsEl, i);
  }

  /** Before switching to the custom order, save what's on screen as it, so
   *  the cards don't jump. (Only in Group by My groups, where the order is
   *  per group; elsewhere the saved order is used as is.) */
  async function seedCustomOrder() {
    if (groupBy !== 'groups') return;
    for (const s of projects.sections) {
      await projects.saveOrder(
        s.group?.id ?? null,
        sorted(s.projects).map((p) => p.path),
      );
    }
  }

  // ── Groups ─────────────────────────────────────────────────────────────────
  let renamingId = $state<number | null>(null);
  let renameValue = $state('');
  let pendingDeleteGroup = $state<ProjectGroup | null>(null);

  /** New group (⌘⇧G), named straight away. */
  export async function newGroup() {
    groupBy = 'groups';
    remember('repos.groupBy', groupBy);
    const id = await projects.createGroup('New group');
    renamingId = id;
    renameValue = 'New group';
  }
  async function commitRename() {
    if (renamingId != null) await projects.renameGroup(renamingId, renameValue);
    renamingId = null;
  }
  async function moveGroup(g: ProjectGroup, dir: 1 | -1) {
    const ids = projects.groups.map((x) => x.id);
    const at = ids.indexOf(g.id);
    const to = at + dir;
    if (to < 0 || to >= ids.length) return;
    [ids[at], ids[to]] = [ids[to], ids[at]];
    await projects.reorderGroups(ids);
  }

  // ── Drag a card into a group, or onto another card to reorder ─────────────
  let dragPath = $state<string | null>(null);
  /** The card a dragged card would land in front of. */
  let dropBefore = $state<string | null>(null);
  async function onCardDrop(e: DragEvent, target: RecentRepo) {
    if (dragGroupId !== null || groupBy !== 'groups') return;
    const path = e.dataTransfer?.getData('text/plain') || dragPath;
    e.preventDefault();
    e.stopPropagation();
    dropBefore = null;
    dragOverKey = null;
    dragPath = null;
    if (!path || path === target.path) return;
    if (sortBy !== 'custom') {
      await seedCustomOrder();
      useCustomOrder();
    }
    await projects.moveProjectBefore(path, target.path);
  }
  let dragOverKey = $state<string | null>(null);
  /** A group being dragged by its header to reorder the groups. */
  let dragGroupId = $state<number | null>(null);
  async function onDrop(e: DragEvent, s: Section) {
    e.preventDefault();
    dragOverKey = null;
    if (dragGroupId !== null) {
      const dragged = dragGroupId;
      dragGroupId = null;
      if (s.group && s.group.id !== dragged) await projects.moveGroupBefore(dragged, s.group.id);
      return;
    }
    const path = e.dataTransfer?.getData('text/plain') || dragPath;
    dragPath = null;
    if (path && groupBy === 'groups') await projects.moveToGroup(path, s.group?.id ?? null);
  }

  // ── Menus and dialogs ──────────────────────────────────────────────────────
  let readmeFor = $state<RecentRepo | null>(null);
  let cardMenu = $state<{ x: number; y: number; project: RecentRepo } | null>(null);
  let groupMenu = $state<{ x: number; y: number; section: Section } | null>(null);
  let settingsRepo = $state<RepoStore | null>(null);
  let settingsOpen = $state(false);
  let addMenu = $state<{ x: number; y: number } | null>(null);

  function openRepoSettings(path: string) {
    // The open repository's own store; any other gets one just for the
    // dialog, not kept (it isn't open, so nothing would ever let it go).
    const repo = peekRepo(path) ?? new RepoStore(path);
    settingsRepo = repo;
    settingsOpen = true;
    if (!repo.loadedOnce) repo.loadAdvanced();
  }
  function openCardMenu(e: MouseEvent, project: RecentRepo) {
    e.preventDefault();
    groupMenu = null;
    cardMenu = { x: e.clientX, y: e.clientY, project };
  }
  function openGroupMenu(e: MouseEvent, section: Section) {
    e.preventDefault();
    e.stopPropagation();
    cardMenu = null;
    groupMenu = { x: e.clientX, y: e.clientY, section };
  }
  // ── Fetch ──────────────────────────────────────────────────────────────────
  const fetchingAny = $derived(Object.values(projectInfo.fetching).some(Boolean));

  /** Fetch these repositories' remotes, then say how it went. */
  async function fetchPaths(paths: string[], what: string) {
    if (!paths.length) return;
    const failed = await projectInfo.fetchRepos(paths);
    if (!failed.length) {
      toast.addToast(`Fetched ${what}.`, 'success', 2500);
      return;
    }
    const name = (p: string) => projects.projects.find((x) => x.path === p)?.name ?? p;
    const first = `${name(failed[0].path)} (${failed[0].message})`;
    const more = failed.length > 1 ? ` and ${plural(failed.length - 1, 'other')}` : '';
    toast.addToast(`Couldn't fetch ${first}${more}.`, 'error', 6000);
  }
  /** Fetch every repository (⌘⌥⇧↓). */
  export function fetchAll() {
    void fetchPaths(
      projects.projects.map((p) => p.path),
      plural(projects.projects.length, 'repository', 'repositories'),
    );
  }
  /** Fetch the selected repository (⌘⌥↓, as in a repository). */
  export function fetchSelected() {
    if (current) void fetchPaths([current.path], current.name);
  }
  /** Pull a repository's current branch from its upstream, then say how it went. */
  async function pullProject(p: RecentRepo) {
    try {
      const outcome = await projectInfo.pullRepo(p.path);
      const message = {
        upToDate: `${p.name} is already up to date.`,
        fastForwarded: `Pulled ${p.name}.`,
        merged: `Pulled and merged into ${p.name}.`,
        rebased: `Pulled ${p.name}; its own commits are now on top.`,
        conflicts: `Pulling ${p.name} stopped on conflicts. Open it to resolve them.`,
      }[outcome];
      if (outcome === 'conflicts')
        toast.addToast(message, 'error', 8000, { label: 'Open', onClick: () => activate(p.path) });
      else toast.addToast(message, 'success', 2500);
    } catch (e) {
      toast.addToast(`Couldn't pull ${p.name}: ${errorText(e)}`, 'error', 6000);
    }
  }
  /** Push a repository's current branch (publishing one that tracks
   *  nothing), then say how it went. */
  async function pushProject(p: RecentRepo) {
    try {
      const { remote, published } = await projectInfo.pushRepo(p.path);
      toast.addToast(
        published ? `Published ${p.name} to ${remote}.` : `Pushed ${p.name}.`,
        'success',
        2500,
      );
    } catch (e) {
      toast.addToast(`Couldn't push ${p.name}: ${errorText(e)}`, 'error', 6000);
    }
  }
  /** Push the selected repository (⌘↑, as in a repository). */
  export function pushSelected() {
    if (current) void pushProject(current);
  }
  /** Pull the selected repository (⌘↓, as in a repository). */
  export function pullSelected() {
    if (current) void pullProject(current);
  }
  function fetchSection(s: Section) {
    void fetchPaths(
      s.projects.map((p) => p.path),
      s.title
        ? `everything in ${s.title}`
        : plural(s.projects.length, 'repository', 'repositories'),
    );
  }

  /** Move to group (⌘G): the card's menu, opened at the selected card. */
  export function moveSelectedToGroup() {
    if (!current) return;
    const el = sectionsEl?.querySelector<HTMLElement>(`[data-nav-index="${navIndex}"]`);
    const r = el?.getBoundingClientRect();
    cardMenu = { x: r ? r.left + 24 : 200, y: r ? r.top + 40 : 200, project: current };
  }
</script>

<svelte:window
  onkeydown={(e) => {
    if (
      e.key === 'Escape' &&
      onBack &&
      !readmeFor &&
      !cardMenu &&
      !groupMenu &&
      !settingsOpen &&
      !pendingDeleteGroup &&
      renamingId == null &&
      !(e.target as HTMLElement).closest?.('input') &&
      !e.defaultPrevented
    ) {
      e.preventDefault();
      onBack();
    }
  }}
/>

<div class="repos motion-rise" data-focus-region="repos">
  <header class="head">
    <h1>Repos</h1>
    <span class="count">{projects.projects.length}</span>
    <span class="grow"></span>
    {#if onMyPullRequests}
      <button class="btn" onclick={onMyPullRequests}>
        My pull requests
        <Kbd single chord={kb.chordFor('my-pull-requests')} />
      </button>
    {/if}
    {#if onBack && backName}
      <button class="btn" onclick={onBack}>
        Back to {backName}
        <Kbd single chord="Escape" />
      </button>
    {/if}
  </header>

  <div class="toolbar">
    <input
      class="filter"
      type="search"
      placeholder="Filter repositories"
      aria-label="Filter repositories"
      spellcheck="false"
      autocomplete="off"
      data-region-filter
      bind:this={searchEl}
      bind:value={query}
      onkeydown={(e) => {
        if (e.key === 'Escape') {
          e.preventDefault();
          if (query) query = '';
          else if (onBack) onBack();
        } else if (e.key === 'ArrowDown' || e.key === 'Enter') {
          e.preventDefault();
          if (navProjects.length) moveTo(e.key === 'Enter' ? 0 : navIndex);
          if (e.key === 'Enter' && navProjects[0] && query) activate(navProjects[0].path);
        }
      }}
    />
    <div class="sort">
      <span>Group by</span>
      <div class="segmented" role="radiogroup" aria-label="Group by" use:radioGroups>
        {#each [{ id: 'groups', label: 'My groups' }, { id: 'folder', label: 'Folder' }, { id: 'none', label: 'None' }] as g (g.id)}
          <button
            role="radio"
            aria-checked={groupBy === g.id}
            class:on={groupBy === g.id}
            onclick={() => {
              groupBy = g.id as GroupBy;
              remember('repos.groupBy', groupBy);
            }}>{g.label}</button
          >
        {/each}
      </div>
    </div>
    <div class="sort">
      <span>Sort</span>
      <Select
        aria-label="Sort"
        value={sortBy}
        options={[
          { value: 'recent', label: 'Recently opened' },
          { value: 'name', label: 'Name' },
          { value: 'custom', label: 'Custom order' },
        ]}
        onchange={(v) => {
          sortBy = v as SortBy;
          remember('repos.sort', sortBy);
        }}
      />
    </div>
    <div
      class="segmented"
      role="radiogroup"
      aria-label="Show as"
      title="Cards or a list ({displayChord(kb.chordFor('toggle-repos-layout') ?? '')})"
      use:radioGroups
    >
      {#each [{ id: 'cards', label: 'Cards' }, { id: 'list', label: 'List' }] as l (l.id)}
        <button
          role="radio"
          aria-checked={layout === l.id}
          class:on={layout === l.id}
          onclick={() => setLayout(l.id as Layout)}>{l.label}</button
        >
      {/each}
    </div>
    <span class="grow"></span>
    <button
      class="btn"
      disabled={fetchingAny || !projects.projects.length}
      title="Fetch every repository's remotes, to see what's new"
      onclick={fetchAll}
      >{fetchingAny ? 'Fetching…' : 'Fetch all'}
      <Kbd single chord={kb.chordFor('fetch-all-repos')} /></button
    >
    <button class="btn" onclick={newGroup}
      >New group <Kbd single chord={kb.chordFor('new-group')} /></button
    >
    <button class="btn" onclick={onClone}
      >Clone… <Kbd single chord={kb.chordFor('clone-repo')} /></button
    >
    <button class="btn primary" onclick={onAddRepo}
      >Add local folder… <Kbd single chord={kb.chordFor('open-repo')} /></button
    >
    <button
      class="btn icon"
      aria-label="More ways to add a repository"
      onclick={(e) => {
        const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
        addMenu = { x: r.right - 180, y: r.bottom + 4 };
      }}>···</button
    >
  </div>

  {#if projects.projects.length === 0 && projects.groups.length === 0}
    <div class="empty">
      <p>No repositories yet.</p>
      <p class="muted">Add a local folder or clone one to keep it here.</p>
    </div>
  {:else if noMatches}
    <div class="empty"><p>No repositories match “{query.trim()}”.</p></div>
  {/if}

  <!-- Handles the arrow keys for the cards inside it. -->
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div
    class="sections"
    bind:this={sectionsEl}
    role="region"
    aria-label="Repos"
    tabindex="-1"
    onkeydown={onCardsKeydown}
  >
    {#each sections as section (section.key)}
      {@const open = isOpen(section)}
      <section
        class="section"
        class:drag-over={dragOverKey === section.key && dragGroupId === null}
        role="group"
        aria-label={section.title || 'Repos'}
        ondragover={(e) => {
          if (groupBy !== 'groups') return;
          e.preventDefault();
          dragOverKey = section.key;
        }}
        ondragleave={(e) => {
          const to = e.relatedTarget as Node | null;
          if (to && (e.currentTarget as HTMLElement).contains(to)) return;
          if (dragOverKey === section.key) dragOverKey = null;
        }}
        ondrop={(e) => onDrop(e, section)}
      >
        {#if !flat(section)}
          <div
            class="group-head"
            class:reorder-target={dragGroupId !== null &&
              dragOverKey === section.key &&
              !!section.group}
            role="presentation"
            draggable={!!section.group && renamingId == null}
            ondragstart={(e) => {
              if (!section.group) return;
              dragGroupId = section.group.id;
              e.dataTransfer?.setData('application/x-group', String(dragGroupId));
            }}
            ondragend={() => (dragGroupId = null)}
            oncontextmenu={(e) => openGroupMenu(e, section)}
          >
            <button
              class="collapse"
              aria-label={open ? `Hide ${section.title}` : `Show ${section.title}`}
              aria-expanded={open}
              onclick={() => setCollapsed(section.key, open)}
            >
              <ChevronIcon direction={open ? 'down' : 'right'} width={13} height={13} />
            </button>
            {#if section.group && renamingId === section.group.id}
              <!-- svelte-ignore a11y_autofocus -->
              <input
                class="rename"
                autofocus
                aria-label="Group name"
                bind:value={renameValue}
                onblur={commitRename}
                onkeydown={(e) => {
                  if (e.key === 'Enter') commitRename();
                  else if (e.key === 'Escape') {
                    e.stopPropagation();
                    renamingId = null;
                  }
                }}
              />
            {:else}
              <span class="group-name" class:mono={!!section.folder}>{section.title}</span>
            {/if}
            <span class="group-meta">
              {plural(section.projects.length, 'repo')}
              {summary(section.projects)}
            </span>
            <span class="rule"></span>
            {#if section.projects.length}
              {@const busy = section.projects.some((p) => projectInfo.fetching[p.path])}
              <button
                class="more fetch"
                disabled={busy}
                title={`Fetch the ${plural(section.projects.length, 'repo')} in ${section.title}`}
                onclick={() => fetchSection(section)}>{busy ? 'Fetching…' : 'Fetch'}</button
              >
            {/if}
            <button
              class="more"
              aria-label={`Options for ${section.title}`}
              onclick={(e) => openGroupMenu(e, section)}>···</button
            >
          </div>
        {/if}

        {#if open}
          <div
            class="grid"
            class:list={layout === 'list'}
            transition:reveal
            role="list"
            aria-label={section.title || 'Repos'}
          >
            {#each section.projects as project (project.path)}
              <div
                class="card-wrap"
                class:dragging={dragPath === project.path}
                role="presentation"
                draggable={groupBy === 'groups'}
                ondragstart={(e) => {
                  dragPath = project.path;
                  if (e.dataTransfer) {
                    e.dataTransfer.effectAllowed = 'move';
                    e.dataTransfer.setData('text/plain', project.path);
                  }
                }}
                ondragend={() => {
                  dragPath = null;
                  dropBefore = null;
                }}
                class:drop-before={dropBefore === project.path && dragPath !== project.path}
                ondragover={(e) => {
                  if (groupBy !== 'groups' || dragGroupId !== null || !dragPath) return;
                  e.preventDefault();
                  dropBefore = project.path;
                }}
                ondragleave={() => {
                  if (dropBefore === project.path) dropBefore = null;
                }}
                ondrop={(e) => onCardDrop(e, project)}
              >
                {#if layout === 'list'}
                  <ProjectRow
                    {project}
                    active={project.path === activePath}
                    navIndex={navIndexOf(project.path)}
                    selected={navIndex === navIndexOf(project.path)}
                    onOpen={() => activate(project.path)}
                    onMenu={(e) => openCardMenu(e, project)}
                    onReadme={() => (readmeFor = project)}
                    fetching={!!projectInfo.fetching[project.path]}
                    fetchChord={kb.chordFor('fetch')}
                    onFetch={() => void fetchPaths([project.path], project.name)}
                    pulling={!!projectInfo.pulling[project.path]}
                    pullChord={kb.chordFor('pull')}
                    onPull={() => void pullProject(project)}
                    pushing={!!projectInfo.pushing[project.path]}
                    pushChord={kb.chordFor('push')}
                    onPush={() => void pushProject(project)}
                  />
                {:else}
                  <ProjectCard
                    {project}
                    active={project.path === activePath}
                    navIndex={navIndexOf(project.path)}
                    selected={navIndex === navIndexOf(project.path)}
                    onOpen={() => activate(project.path)}
                    onMenu={(e) => openCardMenu(e, project)}
                    onReadme={() => (readmeFor = project)}
                    fetching={!!projectInfo.fetching[project.path]}
                    fetchChord={kb.chordFor('fetch')}
                    onFetch={() => void fetchPaths([project.path], project.name)}
                    pulling={!!projectInfo.pulling[project.path]}
                    pullChord={kb.chordFor('pull')}
                    onPull={() => void pullProject(project)}
                    pushing={!!projectInfo.pushing[project.path]}
                    pushChord={kb.chordFor('push')}
                    onPush={() => void pushProject(project)}
                  />
                {/if}
              </div>
            {:else}
              <p class="section-empty">
                {section.group ? 'Drag repositories here, or press ⌘G on one.' : 'Nothing here.'}
              </p>
            {/each}
          </div>
        {/if}
      </section>
    {/each}
  </div>

  {#if navProjects.length}
    <div class="hints">
      <span><Kbd single chord="ArrowUp" /> <Kbd single chord="ArrowDown" /> Move</span>
      <span><Kbd single chord="1" />–<Kbd single chord="9" /> Jump</span>
      <span><Kbd single chord="Enter" /> Open</span>
      <span><Kbd single chord="Space" /> README</span>
      <span><Kbd single chord="Mod+g" /> Move to group</span>
      <span><Kbd single chord={kb.chordFor('fetch')} /> Fetch</span>
      <span><Kbd single chord={kb.chordFor('pull')} /> Pull</span>
      <span><Kbd single chord={kb.chordFor('push')} /> Push</span>
      <span><Kbd single chord="Alt+ArrowUp" /> <Kbd single chord="Alt+ArrowDown" /> Groups</span>
      <span><Kbd single chord={kb.chordFor('toggle-repos-layout')} /> Cards / list</span>
      {#if groupBy === 'groups'}
        <span
          ><Kbd single chord="Alt+ArrowLeft" /> <Kbd single chord="Alt+ArrowRight" /> Reorder</span
        >
      {/if}
    </div>
  {/if}
</div>

{#if readmeFor}
  <ReadmeDialog
    path={readmeFor.path}
    projectName={readmeFor.name}
    onclose={() => (readmeFor = null)}
  />
{/if}

{#if cardMenu}
  {@const p = cardMenu.project}
  {@const pi = projectInfo.info[p.path]?.value}
  <ContextMenu x={cardMenu.x} y={cardMenu.y} open onclose={() => (cardMenu = null)}>
    <CtxItem
      onclick={() => {
        activate(p.path);
        cardMenu = null;
      }}>Open</CtxItem
    >
    <CtxItem
      shortcut="Mod+Enter"
      onclick={() => {
        void openNewWindow(p.path);
        cardMenu = null;
      }}>Open in New Window</CtxItem
    >
    <CtxItem
      onclick={() => {
        readmeFor = p;
        cardMenu = null;
      }}>README</CtxItem
    >
    <CtxItem
      onclick={() => {
        openRepoSettings(p.path);
        cardMenu = null;
      }}>Repository settings…</CtxItem
    >
    <CtxItem
      onclick={() => {
        void projectInfo.loadInfo(p.path);
        void projectInfo.loadLines(p.path, true);
        cardMenu = null;
      }}>Refresh details and line counts</CtxItem
    >
    <CtxItem
      disabled={!!projectInfo.fetching[p.path]}
      onclick={() => {
        void fetchPaths([p.path], p.name);
        cardMenu = null;
      }}>Fetch</CtxItem
    >
    <CtxItem
      disabled={!pi?.upstream || !!projectInfo.pulling[p.path] || !!projectInfo.fetching[p.path]}
      shortcut={kb.chordFor('pull')}
      onclick={() => {
        void pullProject(p);
        cardMenu = null;
      }}>Pull{pi?.behind ? ` ↓${pi.behind}` : ''}</CtxItem
    >
    <CtxItem
      disabled={!pi?.branch ||
        !pi.remotes.length ||
        !!projectInfo.pushing[p.path] ||
        !!projectInfo.pulling[p.path] ||
        !!projectInfo.fetching[p.path]}
      shortcut={kb.chordFor('push')}
      onclick={() => {
        void pushProject(p);
        cardMenu = null;
      }}
      >{pi && !pi.upstream && pi.branch ? 'Publish' : 'Push'}{pi?.ahead
        ? ` ↑${pi.ahead}`
        : ''}</CtxItem
    >
    <CtxSep />
    <CtxItem
      onclick={() => {
        revealPath(p.path);
        cardMenu = null;
      }}>Show in Finder</CtxItem
    >
    <CtxItem
      onclick={() => {
        copyText(p.path, 'Path copied');
        cardMenu = null;
      }}>Copy path</CtxItem
    >
    <CtxSubmenuItem label="Move to group">
      {#each projects.groups as g (g.id)}
        <CtxItem
          disabled={(p.groupId ?? null) === g.id}
          onclick={() => {
            projects.moveToGroup(p.path, g.id);
            cardMenu = null;
          }}>{g.name}</CtxItem
        >
      {/each}
      {#if projects.groups.length > 0}<CtxSep />{/if}
      <CtxItem
        disabled={(p.groupId ?? null) === null}
        onclick={() => {
          projects.moveToGroup(p.path, null);
          cardMenu = null;
        }}>Ungrouped</CtxItem
      >
      <CtxSep />
      <CtxItem
        onclick={async () => {
          cardMenu = null;
          const id = await projects.createGroup('New group');
          await projects.moveToGroup(p.path, id);
          renamingId = id;
          renameValue = 'New group';
        }}>New group…</CtxItem
      >
    </CtxSubmenuItem>
    <CtxSep />
    <CtxItem
      danger
      onclick={() => {
        projects.remove(p.path);
        cardMenu = null;
      }}>Remove from list</CtxItem
    >
  </ContextMenu>
{/if}

{#if groupMenu}
  {@const s = groupMenu.section}
  {@const g = s.group}
  <ContextMenu x={groupMenu.x} y={groupMenu.y} open onclose={() => (groupMenu = null)}>
    {#if g}
      <CtxItem
        onclick={() => {
          renamingId = g.id;
          renameValue = g.name;
          groupMenu = null;
        }}>Rename group…</CtxItem
      >
    {/if}
    {#if s.folder}
      <CtxItem
        onclick={() => {
          revealPath(s.folder ?? '');
          groupMenu = null;
        }}>Show in Finder</CtxItem
      >
    {/if}
    {#if g}
      {@const others = projects.projects.filter((x) => x.groupId !== g.id)}
      <CtxSubmenuItem label="Add repos">
        {#each others as x (x.path)}
          <CtxItem
            onclick={() => {
              projects.moveToGroup(x.path, g.id);
              groupMenu = null;
            }}>{x.name}</CtxItem
          >
        {/each}
      </CtxSubmenuItem>
    {/if}
    <CtxItem
      disabled={!s.projects.length}
      onclick={() => {
        fetchSection(s);
        groupMenu = null;
      }}>Fetch these repos</CtxItem
    >
    <CtxItem
      onclick={() => {
        setCollapsed(s.key, isOpen(s));
        groupMenu = null;
      }}>{isOpen(s) ? 'Hide repos' : 'Show repos'}</CtxItem
    >
    {#if g}
      {@const at = projects.groups.findIndex((x) => x.id === g.id)}
      <CtxItem
        disabled={at <= 0}
        onclick={() => {
          moveGroup(g, -1);
          groupMenu = null;
        }}>Move group up</CtxItem
      >
      <CtxItem
        disabled={at >= projects.groups.length - 1}
        onclick={() => {
          moveGroup(g, 1);
          groupMenu = null;
        }}>Move group down</CtxItem
      >
      <CtxSep />
      <CtxItem
        danger
        onclick={() => {
          pendingDeleteGroup = g;
          groupMenu = null;
        }}>Delete group…</CtxItem
      >
    {/if}
  </ContextMenu>
{/if}

{#if addMenu}
  <ContextMenu x={addMenu.x} y={addMenu.y} open onclose={() => (addMenu = null)}>
    <CtxItem
      onclick={() => {
        addMenu = null;
        onNewRepo();
      }}>New repository…</CtxItem
    >
  </ContextMenu>
{/if}

{#if settingsRepo}
  <RepoSettingsDialog repo={settingsRepo} bind:open={settingsOpen} />
{/if}

{#if pendingDeleteGroup}
  <ConfirmDialog
    title="Delete group?"
    message={`Delete “${pendingDeleteGroup.name}”? Its repositories move back to Ungrouped; nothing on disk changes.`}
    confirmText="Delete group"
    danger
    onconfirm={() => {
      if (pendingDeleteGroup) projects.deleteGroup(pendingDeleteGroup.id);
      pendingDeleteGroup = null;
    }}
    oncancel={() => (pendingDeleteGroup = null)}
  />
{/if}

<style>
  .repos {
    flex: 1;
    min-width: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: var(--spacing-4);
    padding: 22px var(--spacing-8) 18px;
  }
  .head {
    display: flex;
    align-items: baseline;
    gap: var(--spacing-2);
  }
  .head h1 {
    margin: 0;
    font-size: 22px;
    font-weight: var(--font-weight-semibold);
  }
  .count {
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .grow {
    flex: 1;
    min-width: 0;
  }
  .toolbar {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    flex-wrap: wrap;
  }
  .filter {
    /* Doesn't compete with the toolbar's spacer for free space, and never
       narrower than its placeholder (plus WebKit's clear button). */
    flex: 0 1 240px;
    min-width: 180px;
    height: var(--control-height);
    padding: 0 var(--spacing-3);
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg-input);
    color: var(--color-text-primary);
  }
  .filter:focus {
    border-color: var(--color-accent-border);
    outline: none;
  }
  .segmented {
    display: inline-flex;
    align-items: center;
    height: var(--control-height);
    padding: 2px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg-control);
  }
  .sort > span {
    padding: 0 8px;
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .segmented button {
    height: 100%;
    padding: 0 10px;
    border-radius: calc(var(--radius-md) - 2px);
    font-size: var(--font-size-sm);
    color: var(--color-text-secondary);
  }
  .segmented button:hover {
    background: var(--color-bg-hover);
  }
  .segmented button.on {
    background: var(--color-accent-subtle);
    color: var(--color-text-primary);
    font-weight: var(--font-weight-medium);
  }
  .sort {
    display: inline-flex;
    align-items: center;
  }
  .btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: var(--control-height);
    padding: 0 12px;
    border: 1px solid var(--color-border-strong);
    border-radius: var(--radius-md);
    background: var(--color-bg-control);
    color: var(--color-text-primary);
    font-size: var(--font-size-sm);
    font-weight: var(--font-weight-medium);
    white-space: nowrap;
    transition:
      background-color var(--duration-state) var(--ease-out),
      transform var(--duration-state) var(--ease-out);
  }
  .btn:hover {
    background: var(--color-bg-hover);
  }
  .btn:active {
    transform: scale(0.97);
  }
  .btn.icon {
    padding: 0 10px;
    color: var(--color-text-secondary);
  }
  .btn.primary {
    border-color: var(--color-accent);
    background: var(--color-accent);
    color: var(--color-text-on-accent);
    font-weight: var(--font-weight-semibold);
  }
  .btn.primary:hover {
    background: var(--color-accent-hover);
  }
  .btn.primary :global(kbd) {
    background: var(--color-accent-press);
    border-color: var(--color-accent-press);
    color: var(--color-text-on-accent);
  }
  .btn:disabled {
    opacity: 0.55;
    cursor: default;
  }
  .empty {
    padding: var(--spacing-6) 0;
    color: var(--color-text-secondary);
  }
  .empty p {
    margin: 0 0 4px;
  }
  .muted {
    color: var(--color-text-muted);
  }
  .sections {
    display: flex;
    flex-direction: column;
    gap: 18px;
    outline: none;
  }
  .section {
    display: flex;
    flex-direction: column;
    gap: 10px;
    border-radius: var(--radius-xl);
  }
  .section.drag-over {
    outline: 2px dashed var(--color-accent-border);
    outline-offset: 4px;
  }
  .group-head.reorder-target {
    box-shadow: 0 -2px 0 var(--color-accent);
  }
  .group-head[draggable='true'] {
    cursor: grab;
  }
  .group-head {
    display: flex;
    align-items: center;
    gap: var(--spacing-2);
    min-width: 0;
  }
  .collapse,
  .more {
    display: inline-grid;
    place-items: center;
    flex-shrink: 0;
    height: 24px;
    min-width: 24px;
    border-radius: var(--radius-sm);
    color: var(--color-text-muted);
  }
  .more.fetch {
    padding: 0 8px;
    font-size: var(--font-size-xs);
  }
  .more:disabled {
    opacity: 0.6;
  }
  .collapse:hover,
  .more:hover:not(:disabled) {
    background: var(--color-bg-hover);
    color: var(--color-text-primary);
  }
  .group-name {
    flex-shrink: 0;
    font-weight: var(--font-weight-semibold);
  }
  .group-meta {
    flex-shrink: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .rule {
    flex: 1;
    min-width: 16px;
    height: 1px;
    background: var(--color-divider);
  }
  .rename {
    height: 26px;
    padding: 0 8px;
    border: 1px solid var(--color-accent-border);
    border-radius: var(--radius-md);
    background: var(--color-bg-input);
    color: var(--color-text-primary);
    font-weight: var(--font-weight-semibold);
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(400px, 100%), 1fr));
    gap: 14px;
  }
  .card-wrap {
    display: flex;
    min-width: 0;
  }
  .card-wrap > :global(*) {
    flex: 1;
  }
  /* The list view: one line per repository, its columns lined up. */
  .grid.list {
    grid-template-columns: minmax(0, 1fr);
    gap: 2px;
    container: repos-list / inline-size;
  }
  .card-wrap.dragging {
    opacity: 0.4;
  }
  /* Where a dragged card will land: an accent bar on the leading edge of the
     card it goes in front of. */
  .card-wrap {
    position: relative;
  }
  .card-wrap.drop-before::before {
    content: '';
    position: absolute;
    top: 4px;
    bottom: 4px;
    left: -7px;
    width: 3px;
    border-radius: 2px;
    background: var(--color-accent);
  }
  /* In the list, the drop marker runs along the top of the row instead. */
  .grid.list .card-wrap.drop-before::before {
    top: -2px;
    bottom: auto;
    left: 4px;
    right: 4px;
    width: auto;
    height: 3px;
  }
  .section-empty {
    margin: 0;
    font-size: var(--font-size-sm);
    color: var(--color-text-faint);
  }
  .hints {
    display: flex;
    flex-wrap: wrap;
    gap: 18px;
    margin-top: auto;
    padding-top: 10px;
    font-size: var(--font-size-sm);
    color: var(--color-text-muted);
  }
  .hints span {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .mono {
    font-family: var(--font-family-mono);
  }
</style>

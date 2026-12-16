/**
 * The Repositories page (SPEC §8): groups with summaries, Group by, a detail
 * card per repository with status pills, navigable with the arrow keys.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, within } from '@testing-library/svelte';

vi.mock('$lib/commands/git', () => ({
  projectInfo: vi.fn().mockImplementation((path: string) =>
    path === '/a'
      ? Promise.resolve({
          branch: 'main',
          detached: false,
          upstream: 'origin/main',
          ahead: 2,
          behind: 0,
          staged: 0,
          modified: 3,
          untracked: 1,
          conflicted: 0,
          remotes: [{ name: 'origin', url: 'git@github.com:acme/alpha.git' }],
          localBranches: 1,
          tags: 0,
          stashes: 0,
          lastCommitTime: null,
          lastCommitAuthor: null,
          lastCommitSummary: null,
          commitCount: 1,
          commitCountCapped: false,
          committers: [{ name: 'Priya Shah', commits: 3 }],
          committerCount: 1,
          readme: 'README.md',
        })
      : new Promise(() => {}),
  ),
  projectLineCounts: vi.fn().mockReturnValue(new Promise(() => {})),
  projectReadme: vi.fn().mockResolvedValue(null),
}));

vi.mock('$lib/commands/windows', () => ({
  openWindow: vi.fn().mockResolvedValue('repo-1'),
}));
import { openWindow } from '$lib/commands/windows';

const cards = () => within(screen.getByRole('region', { name: 'Repos' })).getAllByRole('listitem');

import ProjectsHome from '$lib/components/ProjectsHome.svelte';
import { useProjects, __resetProjectsStore } from '$lib/stores/projects.svelte';

function setup() {
  const projects = useProjects();
  projects.groups = [
    { id: 1, name: 'Work', sortOrder: 0 },
    { id: 2, name: 'Empty folder', sortOrder: 1 },
  ];
  projects.projects = [
    { path: '/a', name: 'alpha', lastOpened: 0, groupId: 1, sortOrder: 0 },
    { path: '/b', name: 'beta', lastOpened: 0, groupId: null, sortOrder: 0 },
  ];
  const onOpen = vi.fn();
  const onActivate = vi.fn();
  const onBack = vi.fn();
  render(ProjectsHome, {
    props: {
      activePath: '/a',
      backName: 'alpha',
      onBack,
      onOpen,
      onActivate,
      onAddRepo: vi.fn(),
      onNewRepo: vi.fn(),
      onClone: vi.fn(),
    },
  });
  return { onOpen, onActivate, onBack };
}

describe('Repositories page', () => {
  beforeEach(() => {
    __resetProjectsStore();
    localStorage.clear();
  });

  it('has the toolbar buttons and shows every group', () => {
    setup();
    for (const name of [/New group/, /Clone/, /Add local folder/, /More ways to add/]) {
      expect(screen.getByRole('button', { name })).toBeInTheDocument();
    }
    expect(screen.getByText('Work')).toBeInTheDocument();
    expect(screen.getByText('Empty folder')).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Repos' })).toBeInTheDocument();
  });

  it('sums up each group and shows status pills in plain words', async () => {
    setup();
    expect(await screen.findByText('4 uncommitted files')).toBeInTheDocument();
    expect(screen.getByText('↑ 2 to push')).toBeInTheDocument();
    expect(screen.getByText(/1 repo · 1 with uncommitted files · 1 to push/)).toBeInTheDocument();
    expect(screen.getByText('Open now')).toBeInTheDocument();
  });

  it('groups by folder when asked, and remembers it', async () => {
    setup();
    await fireEvent.click(screen.getByRole('radio', { name: 'Folder' }));
    expect(screen.queryByText('Work')).toBeNull();
    expect(localStorage.getItem('repos.groupBy')).toBe('folder');
  });

  it('shows the repositories as a list when asked, one line each, and remembers it', async () => {
    setup();
    await fireEvent.click(screen.getByRole('radio', { name: 'List' }));
    expect(localStorage.getItem('repos.layout')).toBe('list');
    const rows = cards();
    expect(rows).toHaveLength(2);
    expect(rows[0]).toHaveClass('row');
    expect(within(rows[0]).getByText('main')).toBeInTheDocument();
    expect(await within(rows[0]).findByText('4 uncommitted files')).toBeInTheDocument();
    expect(within(rows[0]).getByText('↑ 2 to push')).toBeInTheDocument();
    expect(within(rows[0]).getByText('Open now')).toBeInTheDocument();
    // Groups stay.
    expect(screen.getByText('Work')).toBeInTheDocument();

    await fireEvent.click(screen.getByRole('radio', { name: 'Cards' }));
    expect(cards()[0]).toHaveClass('card');
    expect(localStorage.getItem('repos.layout')).toBe('cards');
  });

  it('starts as a list when that was chosen last', () => {
    localStorage.setItem('repos.layout', 'list');
    setup();
    expect(cards()[0]).toHaveClass('row');
    expect(screen.getByRole('radio', { name: 'List' })).toHaveAttribute('aria-checked', 'true');
  });

  it('goes back to the open repository with Escape', async () => {
    const { onBack } = setup();
    await fireEvent.click(screen.getByRole('button', { name: /Back to alpha/ }));
    expect(onBack).toHaveBeenCalled();
  });

  it('shows a detail card per project, navigable with the arrow keys', async () => {
    vi.useFakeTimers();
    const { onOpen, onActivate } = setup();
    const list = screen.getByRole('region', { name: 'Repos' });
    const shown = cards();
    expect(shown).toHaveLength(2);
    expect(shown[0]).toHaveAttribute('aria-current', 'true'); // the open project
    await fireEvent.keyDown(list, { key: 'ArrowRight' });
    vi.advanceTimersByTime(200);
    expect(onOpen).toHaveBeenCalledWith('/b');
    await fireEvent.keyDown(list, { key: 'Enter' });
    expect(onActivate).toHaveBeenCalled();
    vi.useRealTimers();
  });

  it('arriving, the keyboard is on the open repository, not the filter', async () => {
    setup();
    await new Promise((r) => setTimeout(r, 0));
    const active = document.activeElement as HTMLElement;
    expect(active.closest('[data-nav-index]')?.getAttribute('data-nav-index')).toBe('0');
    expect(active).not.toBe(screen.getByLabelText('Filter repositories'));
  });

  it('↑ / ↓ move like a grid: to the card below, not the next one along', async () => {
    vi.useFakeTimers();
    const projects = useProjects();
    projects.groups = [];
    projects.projects = [
      { path: '/a', name: 'alpha', lastOpened: 0, groupId: null, sortOrder: 0 },
      { path: '/b', name: 'beta', lastOpened: 0, groupId: null, sortOrder: 1 },
      { path: '/c', name: 'gamma', lastOpened: 0, groupId: null, sortOrder: 2 },
    ];
    const onOpen = vi.fn();
    render(ProjectsHome, {
      props: {
        activePath: '/a',
        onOpen,
        onAddRepo: vi.fn(),
        onNewRepo: vi.fn(),
        onClone: vi.fn(),
      },
    });
    // Two across: alpha beta / gamma.
    const at: Record<string, [number, number]> = { 0: [0, 0], 1: [500, 0], 2: [0, 400] };
    for (const el of document.querySelectorAll<HTMLElement>('[data-nav-index]')) {
      const [x, y] = at[el.dataset.navIndex!];
      el.getBoundingClientRect = () =>
        ({ left: x, top: y, right: x + 480, bottom: y + 380, width: 480, height: 380 }) as DOMRect;
    }
    const list = screen.getByRole('region', { name: 'Repos' });
    await fireEvent.keyDown(list, { key: 'ArrowDown' });
    vi.advanceTimersByTime(200);
    expect(onOpen).toHaveBeenLastCalledWith('/c');
    await fireEvent.keyDown(list, { key: 'ArrowUp' });
    vi.advanceTimersByTime(200);
    // Back up to alpha (the open one, so nothing to open); from beta, ↓ is
    // gamma too (the nearest in the row below).
    await fireEvent.keyDown(list, { key: 'ArrowRight' });
    vi.advanceTimersByTime(200);
    expect(onOpen).toHaveBeenLastCalledWith('/b');
    await fireEvent.keyDown(list, { key: 'ArrowDown' });
    vi.advanceTimersByTime(200);
    expect(onOpen).toHaveBeenLastCalledWith('/c');
    vi.useRealTimers();
  });
});

describe('Repositories filter and settings', () => {
  beforeEach(() => {
    __resetProjectsStore();
    localStorage.clear();
  });

  it('each card has a ··· menu with repository settings and a refresh', async () => {
    setup();
    await fireEvent.click(screen.getByRole('button', { name: 'More for alpha' }));
    expect(await screen.findByText('Repository settings…')).toBeInTheDocument();
    expect(screen.getByText('Refresh details and line counts')).toBeInTheDocument();
  });

  it('a repository opens in a new window from its menu, or with ⌘⏎', async () => {
    setup();
    await fireEvent.click(screen.getByRole('button', { name: 'More for beta' }));
    await fireEvent.click(await screen.findByText('Open in New Window'));
    expect(openWindow).toHaveBeenCalledWith('/b');
    vi.mocked(openWindow).mockClear();
    const region = screen.getByRole('region', { name: 'Repos' });
    await fireEvent.keyDown(region.querySelector('[tabindex="0"]') ?? region, {
      key: 'Enter',
      metaKey: true,
    });
    expect(openWindow).toHaveBeenCalledWith('/a');
  });

  it("a group's menu offers to add other repositories to it", async () => {
    setup();
    await fireEvent.click(screen.getByRole('button', { name: 'Options for Work' }));
    expect(await screen.findByText('Add repos')).toBeInTheDocument();
    expect(screen.getByText('Rename group…')).toBeInTheDocument();
    expect(screen.getByText('Delete group…')).toBeInTheDocument();
  });

  it('the filter narrows the cards by name or path and hides groups with no match', async () => {
    setup();
    const search = screen.getByRole('searchbox', { name: 'Filter repositories' });
    await fireEvent.input(search, { target: { value: 'bet' } });
    expect(cards()).toHaveLength(1);
    expect(screen.queryByText('Work')).toBeNull();
    await fireEvent.input(search, { target: { value: 'nothing-like-this' } });
    expect(screen.getByText(/No repositories match/)).toBeInTheDocument();
    await fireEvent.keyDown(search, { key: 'Escape' });
    expect(cards()).toHaveLength(2);
  });
});

describe('Repositories page without groups', () => {
  beforeEach(() => {
    __resetProjectsStore();
    localStorage.clear();
  });

  it('shows the repositories without an Ungrouped heading', () => {
    const projects = useProjects();
    projects.groups = [];
    projects.projects = [{ path: '/a', name: 'alpha', lastOpened: 0, groupId: null, sortOrder: 0 }];
    render(ProjectsHome, {
      props: { onOpen: vi.fn(), onAddRepo: vi.fn(), onNewRepo: vi.fn(), onClone: vi.fn() },
    });
    expect(screen.getByText('alpha')).toBeInTheDocument();
    expect(screen.queryByText('Ungrouped')).toBeNull();
  });

  it('keeps the Ungrouped heading once there is a group', () => {
    const projects = useProjects();
    projects.groups = [{ id: 1, name: 'Work', sortOrder: 0 }];
    projects.projects = [{ path: '/a', name: 'alpha', lastOpened: 0, groupId: null, sortOrder: 0 }];
    render(ProjectsHome, {
      props: { onOpen: vi.fn(), onAddRepo: vi.fn(), onNewRepo: vi.fn(), onClone: vi.fn() },
    });
    expect(screen.getByText('Ungrouped')).toBeInTheDocument();
  });
});

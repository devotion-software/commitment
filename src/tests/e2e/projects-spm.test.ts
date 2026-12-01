/**
 * Single panel mode's Projects panel: the full Projects page (folders and its
 * buttons) with a detail card per project, navigable with the arrow keys.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';

vi.mock('$lib/commands/git', () => ({
  projectInfo: vi.fn().mockReturnValue(new Promise(() => {})),
  projectLineCounts: vi.fn().mockReturnValue(new Promise(() => {})),
  projectReadme: vi.fn().mockResolvedValue(null),
}));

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
  render(ProjectsHome, {
    props: {
      detailed: true,
      activePath: '/a',
      onOpen,
      onActivate,
      onAddRepo: vi.fn(),
      onNewRepo: vi.fn(),
      onClone: vi.fn(),
    },
  });
  return { onOpen, onActivate };
}

describe('Projects panel (single panel mode)', () => {
  beforeEach(() => __resetProjectsStore());

  it('has the Projects page buttons and shows every folder', () => {
    setup();
    for (const name of [/New folder/, /Clone/, /Create repository/, /Add repository/]) {
      expect(screen.getByRole('button', { name })).toBeInTheDocument();
    }
    expect(screen.getByText('Work')).toBeInTheDocument();
    expect(screen.getByText('Empty folder')).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Projects' })).toBeInTheDocument();
  });

  it('shows a detail card per project, navigable with the arrow keys', async () => {
    vi.useFakeTimers();
    const { onOpen, onActivate } = setup();
    const list = screen.getByRole('listbox', { name: 'Projects' });
    const cards = screen.getAllByRole('option');
    expect(cards).toHaveLength(2);
    expect(cards[0]).toHaveAttribute('aria-selected', 'true'); // the open project
    await fireEvent.keyDown(list, { key: 'ArrowRight' });
    vi.advanceTimersByTime(200);
    expect(onOpen).toHaveBeenCalledWith('/b');
    await fireEvent.keyDown(list, { key: 'Enter' });
    expect(onActivate).toHaveBeenCalled();
    vi.useRealTimers();
  });
});

describe('Projects panel search and settings', () => {
  beforeEach(() => __resetProjectsStore());

  it('each card has a repository settings button', () => {
    setup();
    expect(screen.getByRole('button', { name: 'Settings for alpha' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Settings for beta' })).toBeInTheDocument();
  });

  it('search filters the cards by name or path and hides folders with no match', async () => {
    setup();
    const search = screen.getByRole('searchbox', { name: 'Search projects' });
    await fireEvent.input(search, { target: { value: 'bet' } });
    expect(screen.getAllByRole('option')).toHaveLength(1);
    expect(screen.queryByText('Work')).toBeNull();
    await fireEvent.input(search, { target: { value: 'nothing-like-this' } });
    expect(screen.getByText(/No projects match/)).toBeInTheDocument();
    await fireEvent.keyDown(search, { key: 'Escape' });
    expect(screen.getAllByRole('option')).toHaveLength(2);
  });
});

describe('Projects page without folders', () => {
  beforeEach(() => __resetProjectsStore());

  it('shows the projects without an Ungrouped heading', () => {
    const projects = useProjects();
    projects.groups = [];
    projects.projects = [{ path: '/a', name: 'alpha', lastOpened: 0, groupId: null, sortOrder: 0 }];
    render(ProjectsHome, {
      props: { onOpen: vi.fn(), onAddRepo: vi.fn(), onNewRepo: vi.fn(), onClone: vi.fn() },
    });
    expect(screen.getByText('alpha')).toBeInTheDocument();
    expect(screen.queryByText('Ungrouped')).toBeNull();
  });

  it('keeps the Ungrouped heading once there is a folder', () => {
    const projects = useProjects();
    projects.groups = [{ id: 1, name: 'Work', sortOrder: 0 }];
    projects.projects = [{ path: '/a', name: 'alpha', lastOpened: 0, groupId: null, sortOrder: 0 }];
    render(ProjectsHome, {
      props: { onOpen: vi.fn(), onAddRepo: vi.fn(), onNewRepo: vi.fn(), onClone: vi.fn() },
    });
    expect(screen.getByText('Ungrouped')).toBeInTheDocument();
  });
});

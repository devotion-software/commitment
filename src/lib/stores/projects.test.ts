import { describe, it, expect, vi, beforeEach } from 'vitest';
import type { RecentRepo, ProjectGroup } from '$lib/commands/config';

vi.mock('$lib/commands/config', () => ({
  listRecentRepos: vi.fn(),
  removeRecentRepo: vi.fn(),
  listProjectGroups: vi.fn(),
  createProjectGroup: vi.fn(),
  renameProjectGroup: vi.fn(),
  deleteProjectGroup: vi.fn(),
  setProjectGroupOrder: vi.fn(),
  setRepoGroup: vi.fn(),
}));

import * as config from '$lib/commands/config';
import { ProjectsStore } from './projects.svelte';

const mocked = vi.mocked(config);

function repo(path: string, opts: Partial<RecentRepo> = {}): RecentRepo {
  return {
    path,
    name: path.split('/').pop() ?? path,
    lastOpened: 0,
    groupId: null,
    sortOrder: 0,
    ...opts,
  };
}

function group(id: number, name: string, sortOrder = 0): ProjectGroup {
  return { id, name, sortOrder };
}

beforeEach(() => {
  vi.clearAllMocks();
});

describe('ProjectsStore.sections', () => {
  it('splits projects into their folders with ungrouped last', () => {
    const store = new ProjectsStore();
    store.groups = [group(1, 'Work'), group(2, 'Personal')];
    store.projects = [
      repo('/a', { groupId: 1 }),
      repo('/b', { groupId: 2 }),
      repo('/c', { groupId: null }),
    ];

    const sections = store.sections;
    expect(sections.map((s) => s.group?.name ?? 'Ungrouped')).toEqual([
      'Work',
      'Personal',
      'Ungrouped',
    ]);
    expect(sections[0].projects.map((p) => p.path)).toEqual(['/a']);
    expect(sections[2].projects.map((p) => p.path)).toEqual(['/c']);
  });

  it('orders within a folder by sortOrder then recency', () => {
    const store = new ProjectsStore();
    store.groups = [group(1, 'Work')];
    store.projects = [
      repo('/x', { groupId: 1, sortOrder: 1, lastOpened: 100 }),
      repo('/y', { groupId: 1, sortOrder: 0, lastOpened: 50 }),
      repo('/z', { groupId: 1, sortOrder: 0, lastOpened: 200 }),
    ];
    // sortOrder 0 first (z before y by recency), then sortOrder 1.
    expect(store.sections[0].projects.map((p) => p.path)).toEqual(['/z', '/y', '/x']);
  });

  it('omits an empty ungrouped section when folders exist', () => {
    const store = new ProjectsStore();
    store.groups = [group(1, 'Work')];
    store.projects = [repo('/a', { groupId: 1 })];
    expect(store.sections.some((s) => s.group === null)).toBe(false);
  });

  it('has no sections when there are no projects or folders', () => {
    const store = new ProjectsStore();
    store.groups = [];
    store.projects = [];
    expect(store.sections).toEqual([]);
  });
});

describe('ProjectsStore mutations', () => {
  it('moveToGroup assigns the folder and appends after siblings', async () => {
    mocked.setRepoGroup.mockResolvedValue(undefined);
    const store = new ProjectsStore();
    store.groups = [group(1, 'Work')];
    store.projects = [
      repo('/a', { groupId: 1, sortOrder: 0 }),
      repo('/b', { groupId: 1, sortOrder: 3 }),
      repo('/c', { groupId: null }),
    ];

    await store.moveToGroup('/c', 1);

    expect(mocked.setRepoGroup).toHaveBeenCalledWith('/c', 1, 4);
    const moved = store.projects.find((p) => p.path === '/c');
    expect(moved?.groupId).toBe(1);
    expect(moved?.sortOrder).toBe(4);
  });

  it('remove drops the project locally', async () => {
    mocked.removeRecentRepo.mockResolvedValue(undefined);
    const store = new ProjectsStore();
    store.projects = [repo('/a'), repo('/b')];
    await store.remove('/a');
    expect(mocked.removeRecentRepo).toHaveBeenCalledWith('/a');
    expect(store.projects.map((p) => p.path)).toEqual(['/b']);
  });

  it('moveGroupBefore reorders folders and persists positions', async () => {
    mocked.setProjectGroupOrder.mockResolvedValue(undefined);
    const store = new ProjectsStore();
    store.groups = [group(1, 'A', 0), group(2, 'B', 1), group(3, 'C', 2)];

    // Move C before A → order C, A, B.
    await store.moveGroupBefore(3, 1);

    expect(store.groups.map((g) => g.id)).toEqual([3, 1, 2]);
    expect(store.groups.map((g) => g.sortOrder)).toEqual([0, 1, 2]);
    expect(mocked.setProjectGroupOrder).toHaveBeenCalledTimes(3);
    expect(mocked.setProjectGroupOrder).toHaveBeenCalledWith(3, 0);
    expect(mocked.setProjectGroupOrder).toHaveBeenCalledWith(1, 1);
    expect(mocked.setProjectGroupOrder).toHaveBeenCalledWith(2, 2);
  });

  it('moveGroupBefore is a no-op when dragged onto itself', async () => {
    mocked.setProjectGroupOrder.mockResolvedValue(undefined);
    const store = new ProjectsStore();
    store.groups = [group(1, 'A', 0), group(2, 'B', 1)];
    await store.moveGroupBefore(1, 1);
    expect(store.groups.map((g) => g.id)).toEqual([1, 2]);
    expect(mocked.setProjectGroupOrder).not.toHaveBeenCalled();
  });

  it('deleteGroup ungroups its members locally', async () => {
    mocked.deleteProjectGroup.mockResolvedValue(undefined);
    const store = new ProjectsStore();
    store.groups = [group(1, 'Work'), group(2, 'Personal')];
    store.projects = [repo('/a', { groupId: 1 }), repo('/b', { groupId: 2 })];

    await store.deleteGroup(1);

    expect(store.groups.map((g) => g.id)).toEqual([2]);
    expect(store.projects.find((p) => p.path === '/a')?.groupId).toBeNull();
    expect(store.projects.find((p) => p.path === '/b')?.groupId).toBe(2);
  });
});

describe('custom repo order', () => {
  function setup() {
    mocked.setRepoGroup.mockResolvedValue(undefined);
    const store = new ProjectsStore();
    store.groups = [group(1, 'Work')];
    store.projects = [
      repo('/a', { groupId: 1, sortOrder: 0 }),
      repo('/b', { groupId: 1, sortOrder: 1 }),
      repo('/c', { groupId: 1, sortOrder: 2 }),
      repo('/x', { groupId: null, sortOrder: 0 }),
    ];
    return store;
  }
  const order = (store: ProjectsStore, id: number | null) =>
    store.sections.find((s) => (s.group?.id ?? null) === id)!.projects.map((p) => p.path);

  it('moveProjectBefore drops a repo in front of another and persists the group', async () => {
    const store = setup();
    await store.moveProjectBefore('/c', '/a');
    expect(order(store, 1)).toEqual(['/c', '/a', '/b']);
    expect(mocked.setRepoGroup).toHaveBeenCalledWith('/c', 1, 0);
  });

  it('dropping onto a repo in another group moves it there', async () => {
    const store = setup();
    await store.moveProjectBefore('/x', '/b');
    expect(order(store, 1)).toEqual(['/a', '/x', '/b', '/c']);
    expect(store.sections.some((s) => s.group === null)).toBe(false);
  });

  it('moveProjectBy steps one place and stops at the ends', async () => {
    const store = setup();
    expect(await store.moveProjectBy('/a', -1)).toBe(false);
    expect(await store.moveProjectBy('/a', 1)).toBe(true);
    expect(order(store, 1)).toEqual(['/b', '/a', '/c']);
  });
});

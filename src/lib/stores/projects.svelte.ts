import {
  listRecentRepos,
  removeRecentRepo,
  listProjectGroups,
  createProjectGroup,
  renameProjectGroup,
  deleteProjectGroup,
  setProjectGroupOrder,
  setRepoGroup,
  type RecentRepo,
  type ProjectGroup,
} from '$lib/commands/config';

/** A folder plus the projects that live in it, ready for rendering. */
export interface ProjectSection {
  /** The folder, or null for the implicit "Ungrouped" section. */
  group: ProjectGroup | null;
  projects: RecentRepo[];
}

/**
 * Reactive store for the Repositories page and the palette's repository switcher.
 *
 * Projects are backed by the `recent_repos` table (every opened repo is
 * recorded automatically), and can be organised into user-defined folders.
 * Shared singleton so the Repositories page, the palette and the title bar stay in sync.
 */
export class ProjectsStore {
  projects = $state<RecentRepo[]>([]);
  groups = $state<ProjectGroup[]>([]);
  loaded = $state(false);

  /** Projects grouped into folder sections, ungrouped last. */
  get sections(): ProjectSection[] {
    const byGroup = new Map<number | null, RecentRepo[]>();
    for (const p of this.projects) {
      const key = p.groupId ?? null;
      const list = byGroup.get(key) ?? [];
      list.push(p);
      byGroup.set(key, list);
    }
    const order = (list: RecentRepo[]) =>
      [...list].sort((a, b) => a.sortOrder - b.sortOrder || b.lastOpened - a.lastOpened);

    const sections: ProjectSection[] = this.groups.map((group) => ({
      group,
      projects: order(byGroup.get(group.id) ?? []),
    }));
    const ungrouped = order(byGroup.get(null) ?? []);
    // An empty Ungrouped section adds nothing: with folders it's noise, and
    // with no projects at all the page already shows its own empty state.
    if (ungrouped.length > 0) {
      sections.push({ group: null, projects: ungrouped });
    }
    return sections;
  }

  /** Load projects and folders from the backend. */
  async load(): Promise<void> {
    try {
      const [projects, groups] = await Promise.all([listRecentRepos(500), listProjectGroups()]);
      this.projects = projects;
      this.groups = groups;
    } catch {
      // Backend unavailable — leave whatever we have.
    }
    this.loaded = true;
  }

  /** Remove a project from the saved list (does not touch the repo on disk). */
  async remove(path: string): Promise<void> {
    await removeRecentRepo(path);
    this.projects = this.projects.filter((p) => p.path !== path);
  }

  async createGroup(name: string): Promise<number> {
    const id = await createProjectGroup(name.trim() || 'New folder');
    await this.load();
    return id;
  }

  async renameGroup(id: number, name: string): Promise<void> {
    const trimmed = name.trim();
    if (!trimmed) return;
    await renameProjectGroup(id, trimmed);
    this.groups = this.groups.map((g) => (g.id === id ? { ...g, name: trimmed } : g));
  }

  async deleteGroup(id: number): Promise<void> {
    await deleteProjectGroup(id);
    this.groups = this.groups.filter((g) => g.id !== id);
    // Members fall back to ungrouped backend-side; mirror that locally.
    this.projects = this.projects.map((p) => (p.groupId === id ? { ...p, groupId: null } : p));
  }

  /**
   * Reorder folders to match `orderedIds`, persisting each folder's new
   * position. Ids not present are left untouched at the end.
   */
  async reorderGroups(orderedIds: number[]): Promise<void> {
    const rank = new Map(orderedIds.map((id, i) => [id, i]));
    this.groups = [...this.groups]
      .map((g) => (rank.has(g.id) ? { ...g, sortOrder: rank.get(g.id) as number } : g))
      .sort((a, b) => a.sortOrder - b.sortOrder || a.id - b.id);
    await Promise.all(orderedIds.map((id, i) => setProjectGroupOrder(id, i)));
  }

  /** Move folder `draggedId` to sit immediately before `targetId`. */
  async moveGroupBefore(draggedId: number, targetId: number): Promise<void> {
    if (draggedId === targetId) return;
    const ids = this.groups.map((g) => g.id).filter((id) => id !== draggedId);
    const targetIdx = ids.indexOf(targetId);
    if (targetIdx === -1) return;
    ids.splice(targetIdx, 0, draggedId);
    await this.reorderGroups(ids);
  }

  /** A group's projects in their custom order (null: ungrouped). */
  #siblings(groupId: number | null): RecentRepo[] {
    return this.projects
      .filter((p) => (p.groupId ?? null) === groupId)
      .sort((a, b) => a.sortOrder - b.sortOrder || b.lastOpened - a.lastOpened);
  }

  /** Persist `ordered` as group `groupId`'s custom order. */
  async saveOrder(groupId: number | null, ordered: string[]): Promise<void> {
    const rank = new Map(ordered.map((path, i) => [path, i]));
    this.projects = this.projects.map((p) =>
      rank.has(p.path) ? { ...p, groupId, sortOrder: rank.get(p.path) as number } : p,
    );
    await Promise.all(ordered.map((path, i) => setRepoGroup(path, groupId, i)));
  }

  /** Drag-to-reorder: put `path` just before `targetPath`, joining its group. */
  async moveProjectBefore(path: string, targetPath: string): Promise<void> {
    if (path === targetPath) return;
    const target = this.projects.find((p) => p.path === targetPath);
    if (!target) return;
    const groupId = target.groupId ?? null;
    const ids = this.#siblings(groupId)
      .map((p) => p.path)
      .filter((p) => p !== path);
    ids.splice(ids.indexOf(targetPath), 0, path);
    await this.saveOrder(groupId, ids);
  }

  /** Drag-to-reorder onto the end of a group (null: ungrouped). */
  async moveProjectToEnd(path: string, groupId: number | null): Promise<void> {
    const ids = this.#siblings(groupId)
      .map((p) => p.path)
      .filter((p) => p !== path);
    await this.saveOrder(groupId, [...ids, path]);
  }

  /** ⌥← / ⌥→: move a project one place earlier (−1) or later (+1) in its
   *  group. Returns false at either end. */
  async moveProjectBy(path: string, dir: 1 | -1): Promise<boolean> {
    const p = this.projects.find((x) => x.path === path);
    if (!p) return false;
    const groupId = p.groupId ?? null;
    const ids = this.#siblings(groupId).map((x) => x.path);
    const at = ids.indexOf(path);
    const to = at + dir;
    if (to < 0 || to >= ids.length) return false;
    [ids[at], ids[to]] = [ids[to], ids[at]];
    await this.saveOrder(groupId, ids);
    return true;
  }

  /** Move a project into a folder (or null for ungrouped), appending it last. */
  async moveToGroup(path: string, groupId: number | null): Promise<void> {
    const siblings = this.projects.filter((p) => (p.groupId ?? null) === groupId);
    const sortOrder = siblings.reduce((max, p) => Math.max(max, p.sortOrder), -1) + 1;
    await setRepoGroup(path, groupId, sortOrder);
    this.projects = this.projects.map((p) => (p.path === path ? { ...p, groupId, sortOrder } : p));
  }
}

let singleton: ProjectsStore | null = null;

/** Shared saved-projects store. */
export function useProjects(): ProjectsStore {
  if (!singleton) singleton = new ProjectsStore();
  return singleton;
}

/** Test-only: reset the singleton between cases. */
export function __resetProjectsStore(): void {
  singleton = null;
}

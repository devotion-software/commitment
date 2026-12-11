/**
 * Settings › One List for Changes: the Changes page shows every file once,
 * with a tick for staged (a dash when only part of it is), instead of
 * separate Changed and Staged lists.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, within } from '@testing-library/svelte';
import { tick } from 'svelte';
import type { RepoStatus, StatusEntry } from '$lib/types';

vi.mock('$lib/commands/credentials', () => ({
  listAccounts: vi.fn().mockResolvedValue([]),
}));

import ChangesView from '$lib/components/ChangesView.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';
import { __resetPanelsStore } from '$lib/stores/panels.svelte';
import { __resetPreferencesStore, usePreferences } from '$lib/stores/preferences.svelte';

const entry = (path: string, staged: boolean): StatusEntry =>
  ({
    path,
    origPath: null,
    status: 'modified',
    staged,
    unstaged: !staged,
    additions: 2,
    deletions: 1,
  }) as StatusEntry;

function setup(combine: boolean) {
  usePreferences().current = { ...usePreferences().current, combineChangeLists: combine };
  const repo = new RepoStore('/repo');
  repo.status = {
    branch: 'feature/x',
    upstream: null,
    ahead: 0,
    behind: 0,
    detached: false,
    // c.ts is partly staged: in both lists.
    unstaged: [entry('c.ts', false), entry('a.ts', false)],
    staged: [entry('b.ts', true), entry('c.ts', true)],
  } as unknown as RepoStatus;
  repo.remotes = [];
  const stage = vi.spyOn(repo, 'stage').mockResolvedValue();
  const unstage = vi.spyOn(repo, 'unstage').mockResolvedValue();
  const select = vi.spyOn(repo, 'select').mockImplementation(async (file, staged) => {
    repo.selection = { file, staged } as typeof repo.selection;
  });
  render(ChangesView, { props: { repo } });
  return { repo, stage, unstage, select };
}

describe('One list for changes', () => {
  beforeEach(() => {
    localStorage.clear();
    __resetPanelsStore();
    __resetPreferencesStore();
  });

  it('is off by default: separate Changed and Staged lists', () => {
    __resetPreferencesStore();
    expect(usePreferences().current.combineChangeLists).toBe(false);
    setup(false);
    expect(screen.getByRole('listbox', { name: 'Changed files' })).toBeInTheDocument();
    expect(screen.getByRole('listbox', { name: 'Staged files' })).toBeInTheDocument();
  });

  it('lists every file once, ticked when staged and dashed when partly', () => {
    setup(true);
    expect(screen.queryByRole('listbox', { name: 'Staged files' })).toBeNull();
    const list = screen.getByRole('listbox', { name: 'Changed files' });
    const rows = within(list).getAllByRole('option');
    expect(rows.map((r) => r.getAttribute('title'))).toEqual(['a.ts', 'b.ts', 'c.ts']);
    expect(rows.map((r) => r.getAttribute('aria-checked'))).toEqual(['false', 'true', 'mixed']);
    expect(rows[2]).toHaveTextContent('3 of 6 lines staged');
  });

  it('the tick stages or unstages the whole file, without choosing the row', async () => {
    const { stage, unstage, select } = setup(true);
    select.mockClear();
    const rows = within(screen.getByRole('listbox', { name: 'Changed files' })).getAllByRole(
      'option',
    );
    await fireEvent.click(rows[0].querySelector('.tick')!);
    expect(stage).toHaveBeenCalledWith('a.ts');
    await fireEvent.click(rows[1].querySelector('.tick')!);
    expect(unstage).toHaveBeenCalledWith('b.ts');
    await fireEvent.click(rows[2].querySelector('.tick')!);
    expect(stage).toHaveBeenCalledWith('c.ts');
    expect(select).not.toHaveBeenCalled();
  });

  it('Space toggles the selected file, and ↓ moves down the one list', async () => {
    const { repo, stage, unstage } = setup(true);
    const list = screen.getByRole('listbox', { name: 'Changed files' });
    // The first file is picked when the page opens.
    expect(repo.selection?.file).toBe('a.ts');
    const rows = within(list).getAllByRole('option');
    await fireEvent.keyDown(rows[0], { key: ' ' });
    expect(stage).toHaveBeenCalledWith('a.ts');
    await fireEvent.keyDown(rows[0], { key: 'ArrowDown' });
    // b.ts is only staged: its row shows the staged change.
    expect(repo.selection).toMatchObject({ file: 'b.ts', staged: true });
    await fireEvent.keyDown(rows[1], { key: ' ' });
    expect(unstage).toHaveBeenCalledWith('b.ts');
  });

  const selectedTitles = (list: HTMLElement) =>
    within(list)
      .getAllByRole('option')
      .filter((o) => o.getAttribute('aria-selected') === 'true')
      .map((o) => o.getAttribute('title'));

  it('⇧↓ selects several files, and Space stages them all', async () => {
    const { repo } = setup(true);
    const stageAll = vi.spyOn(repo, 'stageAll').mockResolvedValue();
    repo.selection = { file: 'a.ts', staged: false };
    await tick();
    const list = screen.getByRole('listbox', { name: 'Changed files' });
    await fireEvent.keyDown(list, { key: 'ArrowDown', shiftKey: true });
    await tick();
    await fireEvent.keyDown(list, { key: 'ArrowDown', shiftKey: true });
    await tick();
    expect(selectedTitles(list)).toEqual(['a.ts', 'b.ts', 'c.ts']);
    expect(screen.getByRole('button', { name: /^Stage 3/ })).toBeInTheDocument();
    await fireEvent.keyDown(list, { key: ' ' });
    expect(stageAll).toHaveBeenCalledWith(['a.ts', 'b.ts', 'c.ts']);
    // A plain arrow ends the range.
    await fireEvent.keyDown(list, { key: 'ArrowUp' });
    await tick();
    expect(selectedTitles(list)).toEqual(['b.ts']);
  });

  it('⌘A selects every file; Space unstages them when all are staged', async () => {
    const { repo } = setup(true);
    repo.status = {
      ...repo.status!,
      unstaged: [],
      staged: [entry('a.ts', true), entry('b.ts', true)],
    };
    const unstageAll = vi.spyOn(repo, 'unstageAll').mockResolvedValue();
    await tick();
    const list = screen.getByRole('listbox', { name: 'Changed files' });
    await fireEvent.keyDown(list, { key: 'a', metaKey: true });
    await tick();
    expect(selectedTitles(list)).toEqual(['a.ts', 'b.ts']);
    await fireEvent.keyDown(list, { key: ' ' });
    expect(unstageAll).toHaveBeenCalledWith(['a.ts', 'b.ts']);
  });

  it('⇧-click makes a range from the selected file', async () => {
    const { repo } = setup(true);
    repo.selection = { file: 'a.ts', staged: false };
    await tick();
    const list = screen.getByRole('listbox', { name: 'Changed files' });
    await fireEvent.click(within(list).getByRole('option', { name: /c\.ts/ }), { shiftKey: true });
    await tick();
    expect(selectedTitles(list)).toEqual(['a.ts', 'b.ts', 'c.ts']);
  });

  it('dragging down the ticks stages every file it passes, in one go', async () => {
    const { repo, stage, select } = setup(true);
    const stageAll = vi.spyOn(repo, 'stageAll').mockResolvedValue();
    select.mockClear();
    const rows = within(screen.getByRole('listbox', { name: 'Changed files' })).getAllByRole(
      'option',
    );
    // a.ts isn't staged, so the drag stages; b.ts already is, c.ts partly.
    await fireEvent.pointerDown(rows[0].querySelector('.tick')!, { button: 0 });
    await fireEvent.pointerEnter(rows[1]);
    await fireEvent.pointerEnter(rows[2]);
    // While held, the ticks show what they'll be.
    expect(rows.map((r) => r.getAttribute('aria-checked'))).toEqual(['true', 'true', 'true']);
    expect(stageAll).not.toHaveBeenCalled();
    await fireEvent.pointerUp(window);
    await fireEvent.click(rows[2].querySelector('.tick')!); // the release's click
    expect(stageAll).toHaveBeenCalledWith(['a.ts', 'c.ts']);
    expect(stage).not.toHaveBeenCalled();
    expect(select).not.toHaveBeenCalled();
  });

  it('with thousands of files, renders only the rows near view, in number order', async () => {
    usePreferences().current = { ...usePreferences().current, combineChangeLists: true };
    const repo = new RepoStore('/repo');
    repo.status = {
      branch: 'main',
      upstream: null,
      ahead: 0,
      behind: 0,
      detached: false,
      unstaged: Array.from({ length: 3000 }, (_, n) => entry(`f${n}.ts`, false)),
      staged: [],
    } as unknown as RepoStatus;
    repo.remotes = [];
    render(ChangesView, { props: { repo } });
    const list = screen.getByRole('listbox', { name: 'Changed files' });
    const rows = within(list).getAllByRole('option');
    expect(rows.length).toBeLessThan(200);
    expect(rows.slice(0, 3).map((r) => r.getAttribute('title'))).toEqual([
      'f0.ts',
      'f1.ts',
      'f2.ts',
    ]);
    expect(list.querySelector('.spacer')).not.toBeNull();
  });
});

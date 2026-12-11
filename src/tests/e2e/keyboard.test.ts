/**
 * Keyboard-first behaviour: input-mode tracking, focus handed back when overlays close, the `?` help overlay, and
 * single-key file actions / Esc in the changes view.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, within } from '@testing-library/svelte';
import type { DiffViewerActions, FileDiff, RepoStatus } from '$lib/types';

vi.mock('$lib/commands/advanced', () => ({
  stashList: vi.fn().mockResolvedValue([]),
  listWorktrees: vi.fn().mockResolvedValue([]),
  listSubmodules: vi.fn().mockResolvedValue([]),
  lfsStatus: vi.fn().mockResolvedValue({ patterns: [] }),
  getSigningConfig: vi
    .fn()
    .mockResolvedValue({ signCommits: false, signingKey: null, format: null }),
  bisectState: vi.fn().mockResolvedValue({
    inProgress: false,
    current: null,
    remaining: 0,
    firstBad: null,
    possiblyFirstBad: [],
  }),
  operationState: vi.fn().mockResolvedValue({ kind: 'clean', conflicted: [] }),
}));

// The accounts store (used for the commit-author picker) loads over IPC.
vi.mock('$lib/commands/credentials', () => ({
  listAccounts: vi.fn().mockResolvedValue([]),
}));

import { trackInputMode } from '$lib/keyboard/inputMode';
import { restoreFocus } from '$lib/actions/restoreFocus';
import KeyboardHelp from '$lib/components/KeyboardHelp.svelte';
import { useKeybindings, __resetKeybindingsStore } from '$lib/stores/keybindings.svelte';
import ChangesView from '$lib/components/ChangesView.svelte';
import DiffViewer from '$lib/components/DiffViewer.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';
import { usePanels, __resetPanelsStore } from '$lib/stores/panels.svelte';
import { tick } from 'svelte';

const nextFrame = () => new Promise((r) => requestAnimationFrame(() => r(null)));

describe('input mode', () => {
  it('switches to keyboard on a key press and back to pointer on a click', () => {
    const stop = trackInputMode();
    const html = document.documentElement;
    expect(html.dataset.input).toBe('pointer');
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown' }));
    expect(html.dataset.input).toBe('keyboard');
    // A lone modifier doesn't count (e.g. holding ⌘ before clicking).
    window.dispatchEvent(new Event('pointerdown'));
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Meta' }));
    expect(html.dataset.input).toBe('pointer');
    stop();
  });
});

describe('restoreFocus', () => {
  it('hands focus back to what had it when the overlay closes', async () => {
    const opener = document.createElement('button');
    document.body.appendChild(opener);
    opener.focus();
    const overlay = document.createElement('div');
    const action = restoreFocus(overlay);
    opener.blur(); // the overlay took focus, then went away
    action.destroy();
    await nextFrame();
    expect(document.activeElement).toBe(opener);
    opener.remove();
  });
});

describe('keyboard help', () => {
  it('lists keys and puts the current panel first', () => {
    render(KeyboardHelp, { props: { open: true, region: 'changes' } });
    const sections = screen.getAllByRole('heading', { level: 3 });
    expect(sections[0]).toHaveTextContent('Changed files');
    expect(sections[0]).toHaveTextContent('This panel');
    expect(screen.getByText(/^Discard changes/)).toBeInTheDocument();
  });

  it('lists every shortcut that has a key, each once — Switch to Main Branch included', () => {
    render(KeyboardHelp, { props: { open: true } });
    expect(screen.getByText('Switch to Main Branch')).toBeInTheDocument();
    expect(screen.getByText('Copy Commit SHA')).toBeInTheDocument();
    // Ones the sections already describe in their own words aren't repeated.
    expect(screen.getAllByText('Push')).toHaveLength(1);
    expect(screen.getAllByText('Command palette')).toHaveLength(1);
    expect(screen.queryByText('Command Palette')).not.toBeInTheDocument();
  });

  it('has Stashes, the fuller History and Pull requests keys, and Checks among the views', () => {
    render(KeyboardHelp, { props: { open: true } });
    const stashes = screen.getByRole('heading', { level: 3, name: 'Stashes' }).closest('section')!;
    expect(within(stashes).getByText('Restore and delete the stash')).toBeInTheDocument();
    expect(within(stashes).getByText('Rename the stash')).toBeInTheDocument();
    const history = screen.getByRole('heading', { level: 3, name: 'History' }).closest('section')!;
    expect(within(history).getByText(/Go to a branch/)).toBeInTheDocument();
    expect(within(history).getByText(/Into the commit's files/)).toBeInTheDocument();
    expect(screen.getByText(/^Reply: the first open conversation/)).toBeInTheDocument();
    expect(screen.getByText(/Pull requests \/ Checks$/)).toBeInTheDocument();
    // Described in a section, so not repeated under "More".
    expect(screen.queryByText(/^Unstage the File \(in the staged list\)/)).toBeNull();
  });

  it('shows a remapped view key where it is described', async () => {
    __resetKeybindingsStore();
    await useKeybindings().rebind('reply-pr', 'Mod+Shift+m');
    render(KeyboardHelp, { props: { open: true } });
    const row = screen.getByText(/^Reply: the first open conversation/).closest('.row')!;
    expect(row).toHaveTextContent(/⌘|Ctrl/);
    expect(row).not.toHaveTextContent(/^m/);
    __resetKeybindingsStore();
  });

  it('scrolls with the arrow, page and Home / End keys', async () => {
    render(KeyboardHelp, { props: { open: true, region: 'changes' } });
    const help = screen.getByRole('document');
    Object.defineProperty(help, 'clientHeight', { value: 400, configurable: true });
    Object.defineProperty(help, 'scrollHeight', { value: 2000, configurable: true });
    const key = (k: string, o: KeyboardEventInit = {}) =>
      fireEvent.keyDown(window, { key: k, ...o });
    await key('ArrowDown');
    expect(help.scrollTop).toBe(40);
    await key('PageDown');
    expect(help.scrollTop).toBe(400);
    await key('ArrowUp');
    expect(help.scrollTop).toBe(360);
    await key('Home');
    expect(help.scrollTop).toBe(0);
    await key('End');
    expect(help.scrollTop).toBeGreaterThan(0);
  });
});

describe('changes view keys', () => {
  beforeEach(() => {
    localStorage.clear();
    __resetPanelsStore();
  });

  const entry = (path: string, staged: boolean, additions = 1, deletions = 0) => ({
    path,
    origPath: null,
    status: 'modified' as const,
    staged,
    unstaged: !staged,
    additions,
    deletions,
  });

  function setup(over: Partial<RepoStatus> = {}) {
    const repo = new RepoStore('/repo');
    repo.status = {
      branch: 'main',
      upstream: null,
      ahead: 0,
      behind: 0,
      detached: false,
      staged: [entry('b.ts', true)],
      unstaged: [entry('a.ts', false)],
      ...over,
    } as RepoStatus;
    repo.selection = { file: 'a.ts', staged: false };
    vi.spyOn(repo, 'select').mockImplementation(async (file, staged) => {
      repo.selection = { file, staged };
    });
    const stage = vi.spyOn(repo, 'stage').mockResolvedValue();
    const unstage = vi.spyOn(repo, 'unstage').mockResolvedValue();
    const discard = vi.spyOn(repo, 'discard').mockResolvedValue();
    render(ChangesView, { props: { repo } });
    // Absent when Changed is empty; tests that use it always have a file.
    const list = screen.queryByRole('listbox', { name: 'Changed files' }) as HTMLElement;
    return { repo, list, stage, unstage, discard };
  }

  it('clicking a file selects it; with details hidden its preview unfolds', async () => {
    usePanels().setDetails(false);
    const { repo } = setup();
    await fireEvent.click(screen.getByRole('option', { name: /a\.ts/ }));
    expect(repo.select).toHaveBeenCalledWith('a.ts', false);
    expect(screen.getByRole('button', { name: /Open full diff/ })).toBeInTheDocument();
    // Open full diff shows the details panel and folds the preview away.
    await fireEvent.click(screen.getByRole('button', { name: /Open full diff/ }));
    expect(usePanels().details).toBe(true);
    expect(screen.queryByRole('button', { name: /Open full diff/ })).toBeNull();
  });

  it('with the details panel open, choosing a file shows no inline preview', async () => {
    setup();
    await fireEvent.click(screen.getByRole('option', { name: /a\.ts/ }));
    expect(screen.queryByRole('button', { name: /Open full diff/ })).toBeNull();
  });

  it('selects the first changed file once the status arrives', async () => {
    const repo = new RepoStore('/repo');
    const select = vi.spyOn(repo, 'select').mockImplementation(async (file, staged) => {
      repo.selection = { file, staged };
    });
    render(ChangesView, { props: { repo } });
    await tick();
    expect(select).not.toHaveBeenCalled();
    repo.status = {
      branch: 'main',
      upstream: null,
      ahead: 0,
      behind: 0,
      detached: false,
      staged: [],
      unstaged: [entry('a.ts', false), entry('c.ts', false)],
    } as RepoStatus;
    await tick();
    expect(select).toHaveBeenCalledWith('a.ts', false);
  });

  it('stage all (⌘⇧S) keeps the keyboard on the selected file in Staged', async () => {
    const { repo } = setup({ unstaged: [entry('a.ts', false), entry('c.ts', false)] });
    vi.spyOn(repo, 'stageAll').mockImplementation(async () => {
      repo.status = {
        ...repo.status!,
        staged: [entry('a.ts', true), entry('b.ts', true), entry('c.ts', true)],
        unstaged: [],
      };
    });
    screen.getByRole('option', { name: /a\.ts/ }).focus();
    repo.changesAction = { kind: 'stage-all', n: 1 };
    await vi.waitFor(() => {
      const row = screen.getByRole('option', { name: /a\.ts/ });
      expect(row.closest('[data-file-list]')).toHaveAttribute('data-file-list', 'staged');
      expect(document.activeElement).toBe(row);
    });
    expect(repo.selection).toEqual({ file: 'a.ts', staged: true });
    expect(repo.changesAction).toBeNull();
  });

  it('focus on the empty part of the page goes on to the selected file', async () => {
    const { list } = setup();
    const root = list.closest<HTMLElement>('.changes')!;
    root.focus();
    expect(document.activeElement).toBe(screen.getByRole('option', { name: /a\.ts/ }));
  });

  it('s and d are left for the panel-jump keys', async () => {
    const { list, stage, discard } = setup();
    await fireEvent.keyDown(list, { key: 's' });
    await fireEvent.keyDown(list, { key: 'd' });
    expect(stage).not.toHaveBeenCalled();
    expect(discard).not.toHaveBeenCalled();
  });

  it('Space stages in Changed; Space and u unstage in Staged', async () => {
    const { repo, list, stage, unstage } = setup();
    await fireEvent.keyDown(list, { key: ' ' });
    expect(stage).toHaveBeenCalledWith('a.ts');
    repo.selection = { file: 'b.ts', staged: true };
    const stagedList = screen.getByRole('listbox', { name: 'Staged files' });
    await fireEvent.keyDown(stagedList, { key: 'u' });
    expect(unstage).toHaveBeenCalledWith('b.ts');
    await fireEvent.keyDown(stagedList, { key: ' ' });
    expect(unstage).toHaveBeenCalledTimes(2);
  });

  it('Tab from a file goes into the commit summary, and ⇧Tab comes back', async () => {
    const { list } = setup();
    await fireEvent.keyDown(list, { key: 'Tab' });
    const summary = screen.getByRole('textbox', { name: 'Commit summary' });
    expect(document.activeElement).toBe(summary);
    await fireEvent.keyDown(summary, { key: 'Tab', shiftKey: true });
    await tick();
    expect(document.activeElement?.closest('[role="listbox"]')).toBeTruthy();
  });

  it('↓ off the end of Changed carries on into Staged, and ↑ comes back', async () => {
    const { repo, list } = setup();
    await fireEvent.keyDown(list, { key: 'ArrowDown' });
    expect(repo.selection).toEqual({ file: 'b.ts', staged: true });
    const stagedList = screen.getByRole('listbox', { name: 'Staged files' });
    await fireEvent.keyDown(stagedList, { key: 'ArrowUp' });
    expect(repo.selection).toEqual({ file: 'a.ts', staged: false });
  });

  it('↓ off the last file carries on into Committed, and ↑ comes back', async () => {
    const { repo } = setup({ ahead: 1 });
    repo.remotes = [{ name: 'origin', url: 'git@github.com:acme/shop.git' }] as never;
    repo.unpushed = [
      {
        oid: 'a41c9e2aaaa',
        shortOid: 'a41c9e2',
        summary: 'Validate postcode',
        timestamp: 0,
        additions: 1,
        deletions: 0,
      },
    ] as never;
    repo.selection = { file: 'b.ts', staged: true };
    await tick();
    const stagedList = screen.getByRole('listbox', { name: 'Staged files' });
    await fireEvent.keyDown(stagedList, { key: 'ArrowDown' });
    await tick();
    const row = screen.getByRole('option', { name: /Validate postcode/ });
    expect(repo.selection).toBeNull();
    expect(row).toHaveAttribute('aria-selected', 'true');
    expect(document.activeElement).toBe(row);
    await fireEvent.keyDown(row, { key: 'ArrowUp' });
    await tick();
    expect(repo.selection).toEqual({ file: 'b.ts', staged: true });
    expect(row).toHaveAttribute('aria-selected', 'false');
  });

  it('a file whose last lines were staged stays selected, now in Staged', async () => {
    const { repo } = setup();
    repo.status = {
      ...repo.status!,
      unstaged: [entry('c.ts', false)],
      staged: [entry('a.ts', true)],
    };
    await tick();
    expect(repo.selection).toEqual({ file: 'a.ts', staged: true });
  });

  it('the page has one way in: only the selected file is a tab stop', async () => {
    const { repo } = setup();
    repo.selection = { file: 'b.ts', staged: true };
    await tick();
    const stops = document.querySelectorAll('[data-nav-index][tabindex="0"]');
    expect(stops).toHaveLength(1);
    expect(stops[0]).toHaveAccessibleName(/b\.ts/);
  });

  it('⌘A selects every file in the list, and Space stages them all', async () => {
    const { repo, list } = setup({
      unstaged: [entry('a.ts', false), entry('c.ts', false), entry('d.ts', false)],
    });
    const stageAll = vi.spyOn(repo, 'stageAll').mockResolvedValue();
    await fireEvent.keyDown(list, { key: 'a', metaKey: true });
    await tick();
    const selected = within(list)
      .getAllByRole('option')
      .filter((o) => o.getAttribute('aria-selected') === 'true');
    expect(selected).toHaveLength(3);
    await fireEvent.keyDown(list, { key: ' ' });
    expect(stageAll).toHaveBeenCalledWith(['a.ts', 'c.ts', 'd.ts']);
  });

  it('⇧↓ selects several files and Space stages them all', async () => {
    const { repo, list } = setup({
      unstaged: [entry('a.ts', false), entry('c.ts', false), entry('d.ts', false)],
    });
    const stageAll = vi.spyOn(repo, 'stageAll').mockResolvedValue();
    await fireEvent.keyDown(list, { key: 'ArrowDown', shiftKey: true });
    await tick();
    await fireEvent.keyDown(list, { key: 'ArrowDown', shiftKey: true });
    await tick();
    const selected = within(list)
      .getAllByRole('option')
      .filter((o) => o.getAttribute('aria-selected') === 'true');
    expect(selected).toHaveLength(3);
    expect(screen.getByRole('button', { name: /^Stage 3/ })).toBeInTheDocument();
    await fireEvent.keyDown(list, { key: ' ' });
    expect(stageAll).toHaveBeenCalledWith(['a.ts', 'c.ts', 'd.ts']);
  });

  it('a plain arrow ends the range', async () => {
    const { list } = setup({ unstaged: [entry('a.ts', false), entry('c.ts', false)] });
    await fireEvent.keyDown(list, { key: 'ArrowDown', shiftKey: true });
    await tick();
    await fireEvent.keyDown(list, { key: 'ArrowUp' });
    await tick();
    const selected = within(list)
      .getAllByRole('option')
      .filter((o) => o.getAttribute('aria-selected') === 'true');
    expect(selected).toHaveLength(1);
  });

  it('a long file list renders only the rows near view, and End still reaches the last', async () => {
    const many = Array.from({ length: 400 }, (_, i) =>
      entry(`f${String(i).padStart(3, '0')}.ts`, false),
    );
    const { repo, list } = setup({ unstaged: many, staged: [] });
    repo.selection = { file: 'f000.ts', staged: false };
    await tick();
    expect(within(list).getAllByRole('option').length).toBeLessThan(50);
    await fireEvent.keyDown(list, { key: 'End' });
    await vi.waitFor(() => expect(repo.selection).toEqual({ file: 'f399.ts', staged: false }));
    expect(document.activeElement).toBe(within(list).getByRole('option', { name: /f399\.ts/ }));
  });

  it('⌘⌫ asks before discarding the selected file; a plain ⌫ does nothing', async () => {
    const { list, discard } = setup();
    await fireEvent.keyDown(list, { key: 'Backspace' });
    expect(screen.queryByText(/Discard all changes to “a.ts”/)).toBeNull();
    await fireEvent.keyDown(list, { key: 'Backspace', metaKey: true });
    expect(discard).not.toHaveBeenCalled();
    expect(screen.getByText(/Discard all changes to “a.ts”/)).toBeInTheDocument();
  });

  it('⇧↓ then ⌘⌫ discards several files; ⇧-click makes the range too', async () => {
    const { repo, list } = setup({
      unstaged: [entry('a.ts', false), entry('c.ts', false), entry('d.ts', false)],
    });
    const many = vi.spyOn(repo, 'discardFiles').mockResolvedValue();
    await fireEvent.keyDown(list, { key: 'ArrowDown', shiftKey: true });
    await fireEvent.keyDown(list, { key: 'Backspace', metaKey: true });
    const dialog = screen.getByRole('dialog', { name: 'Discard changes to 2 files?' });
    expect(dialog).toHaveTextContent('anything staged is kept');
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Discard 2' }));
    expect(many).toHaveBeenCalledWith(['a.ts', 'c.ts'], false);
    // ⇧-click from the selected file.
    repo.selection = { file: 'a.ts', staged: false };
    await tick();
    await fireEvent.click(screen.getByRole('option', { name: /d\.ts/ }), { shiftKey: true });
    await fireEvent.click(screen.getByRole('button', { name: /^Discard 3…/ }));
    await fireEvent.click(
      within(screen.getByRole('dialog')).getByRole('button', { name: 'Discard 3' }),
    );
    expect(many).toHaveBeenLastCalledWith(['a.ts', 'c.ts', 'd.ts'], false);
  });

  it('⌘⌫ in Staged discards the file staged changes and all', async () => {
    const { repo } = setup();
    const many = vi.spyOn(repo, 'discardFiles').mockResolvedValue();
    repo.selection = { file: 'b.ts', staged: true };
    await tick();
    const stagedList = screen.getByRole('listbox', { name: 'Staged files' });
    await fireEvent.keyDown(stagedList, { key: 'Backspace', metaKey: true });
    const dialog = screen.getByRole('dialog');
    expect(dialog).toHaveTextContent('staged or not');
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Discard' }));
    expect(many).toHaveBeenCalledWith(['b.ts'], true);
  });

  it('Discard all (from the palette) always asks, then discards everything', async () => {
    const { repo } = setup();
    const many = vi.spyOn(repo, 'discardFiles').mockResolvedValue();
    repo.changesAction = { kind: 'discard-all', n: 1 };
    const dialog = await screen.findByRole('dialog', { name: 'Discard all changes?' });
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Discard 2' }));
    expect(many).toHaveBeenCalledWith(['b.ts', 'a.ts'], true);
  });

  it('Esc in the commit message steps back to the file list', async () => {
    setup();
    const box = screen.getByPlaceholderText('Summary (required)');
    box.focus();
    await fireEvent.keyDown(box, { key: 'Escape' });
    expect(document.activeElement?.closest('[role="listbox"]')).not.toBeNull();
  });

  it('shows a partly staged file in both lists, saying how much is on each side', () => {
    setup({
      staged: [entry('a.ts', true, 9, 3)],
      unstaged: [entry('a.ts', false, 4, 0)],
    });
    expect(screen.getByText(/Partly staged · 4 lines not staged/)).toBeInTheDocument();
    expect(screen.getByText(/Partly staged · 12 of 16 lines/)).toBeInTheDocument();
  });

  it('Committed lists the commits to push; a click shows one in the panel, ⇧⏎ in History', async () => {
    const repo = new RepoStore('/repo');
    repo.status = {
      branch: 'main',
      upstream: 'origin/main',
      ahead: 2,
      behind: 0,
      detached: false,
      staged: [],
      unstaged: [],
    } as RepoStatus;
    repo.remotes = [{ name: 'origin', url: 'git@github.com:acme/web.git' }];
    const commit = (oid: string, summary: string, additions: number, deletions: number) => ({
      oid,
      shortOid: oid.slice(0, 7),
      summary,
      body: '',
      author: 'Priya',
      authorEmail: 'p@example.com',
      timestamp: Math.floor(Date.now() / 1000),
      parents: [],
      additions,
      deletions,
    });
    repo.unpushed = [
      commit('a41c9e2aaaa', 'Validate postcode format', 49, 2),
      commit('7be03f1bbbb', 'Add address step to checkout', 36, 44),
    ];
    const setView = vi.spyOn(repo, 'setView').mockResolvedValue();
    const selectCommit = vi.spyOn(repo, 'selectCommit').mockResolvedValue();
    const push = vi.spyOn(repo, 'push').mockResolvedValue();
    render(ChangesView, { props: { repo } });

    const list = screen.getByRole('listbox', { name: 'Commits not on GitHub yet' });
    const rows = within(list).getAllByRole('option');
    expect(rows).toHaveLength(2);
    expect(rows[0]).toHaveTextContent('Validate postcode format');
    expect(rows[0]).toHaveTextContent('a41c9e2');
    expect(rows[0]).toHaveTextContent('+49');
    expect(rows[1]).toHaveTextContent('−44');

    await fireEvent.click(rows[1]);
    await tick();
    // The panel shows it, here on Changes.
    expect(setView).not.toHaveBeenCalled();
    expect(repo.changesCommit).toBe('7be03f1bbbb');
    expect(selectCommit).toHaveBeenCalledWith('7be03f1bbbb');
    expect(rows[1]).toHaveAttribute('aria-selected', 'true');
    expect(usePanels().details).toBe(true);
    // Clicking it again closes the panel; once more opens it.
    await fireEvent.click(rows[1]);
    expect(usePanels().details).toBe(false);
    expect(rows[1]).toHaveAttribute('aria-selected', 'true');
    await fireEvent.click(rows[1]);
    expect(usePanels().details).toBe(true);
    // ↑ shows the one above.
    await fireEvent.keyDown(rows[1], { key: 'ArrowUp' });
    await tick();
    expect(repo.changesCommit).toBe('a41c9e2aaaa');
    // ⇧⏎: in History.
    await fireEvent.keyDown(rows[0], { key: 'Enter', shiftKey: true });
    expect(setView).toHaveBeenCalledWith('history');

    await fireEvent.click(screen.getByRole('button', { name: /Push 2/ }));
    expect(push).toHaveBeenCalledWith('origin');
  });

  it('a branch only on this computer: Publish, and a grey "local only" remote card', async () => {
    const repo = new RepoStore('/repo');
    repo.status = {
      branch: 'feature/x',
      upstream: null,
      ahead: 0,
      behind: 0,
      detached: false,
      staged: [],
      unstaged: [],
    } as RepoStatus;
    repo.remotes = [{ name: 'origin', url: 'git@gitlab.com:acme/web.git' }];
    repo.unpushed = [
      {
        oid: 'a41c9e2aaaa',
        shortOid: 'a41c9e2',
        summary: 'Start the sidebar',
        body: '',
        author: 'Priya',
        authorEmail: 'p@example.com',
        timestamp: Math.floor(Date.now() / 1000),
        parents: [],
        additions: 1,
        deletions: 0,
      },
    ];
    const push = vi.spyOn(repo, 'push').mockResolvedValue();
    render(ChangesView, { props: { repo } });

    expect(screen.queryByText(/Pushing publishes it/)).toBeNull();
    expect(screen.queryByRole('button', { name: /Push 1/ })).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: /Publish 1/ }));
    expect(push).toHaveBeenCalled();

    expect(screen.getByText(/branch is local only/)).toBeInTheDocument();
    const title = screen.getByRole('heading', { name: /On GitLab/ });
    expect(title).toHaveClass('muted');
    expect(title).not.toHaveClass('success');
  });

  it('collapsing a section clears its selection and hides its Stage button', async () => {
    const { repo } = setup();
    expect(screen.getByRole('button', { name: /^Stage Space/ })).toBeInTheDocument();
    // Nothing selected in Staged: no (useless) Unstage button.
    expect(screen.queryByRole('button', { name: /^Unstage Space/ })).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: /^Show or hide Changed/ }));
    await tick();
    expect(repo.selection).toBeNull();
    expect(screen.queryByRole('button', { name: /^Stage Space/ })).toBeNull();
  });

  it('with no file selected, ↓ picks the first file and opens its section', async () => {
    const { repo } = setup();
    const chev = screen.getByRole('button', { name: /^Show or hide Changed/ });
    // The count is in its name, in words.
    expect(chev).toHaveAccessibleName(/^Show or hide Changed, \d+ files?$/);
    await fireEvent.click(chev);
    await tick();
    expect(repo.selection).toBeNull();
    await fireEvent.keyDown(chev, { key: 'ArrowDown' });
    await tick();
    expect(chev).toHaveAttribute('aria-expanded', 'true');
    expect(repo.selection).toEqual({ file: 'a.ts', staged: false });
    expect(document.activeElement).toBe(screen.getByRole('option', { name: /a\.ts/ }));
  });

  it('a section with nothing to do shows no buttons', () => {
    setup({ unstaged: [] });
    expect(screen.queryByRole('button', { name: /Stage all/ })).toBeNull();
    expect(screen.queryByRole('button', { name: /^Stash/ })).toBeNull();
    expect(screen.getByRole('button', { name: /Unstage all/ })).toBeInTheDocument();
  });

  it('a section with nothing to do is collapsed and faded until opened by hand, which unfades it', async () => {
    const { repo } = setup({ ahead: 0 });
    const committed = screen.getByRole('button', { name: /^Show or hide Committed/ });
    expect(committed).toHaveAttribute('aria-expanded', 'false');
    expect(committed.closest('section')).toHaveClass('faded');
    expect(screen.getByRole('button', { name: /^Show or hide Changed/ })).toHaveAttribute(
      'aria-expanded',
      'true',
    );
    await fireEvent.click(committed);
    expect(committed).toHaveAttribute('aria-expanded', 'true');
    // Opened, it's shown at full strength.
    expect(committed.closest('section')).not.toHaveClass('faded');
    expect(screen.getByText('This repository has no remote yet.')).toBeInTheDocument();
    // The next state-changing action hands it back to auto.
    repo.resetSections();
    await tick();
    expect(committed).toHaveAttribute('aria-expanded', 'false');
  });
});

function twoHunkDiff(): FileDiff {
  const ctx = (n: number) => ({
    kind: 'context' as const,
    oldLineno: n,
    newLineno: n,
    content: `l${n}\n`,
    staged: false,
  });
  const add = (n: number) => ({
    kind: 'addition' as const,
    oldLineno: null,
    newLineno: n,
    content: `add${n}\n`,
    staged: false,
  });
  return {
    path: 'f.ts',
    oldPath: null,
    status: 'modified',
    binary: false,
    hunks: [
      {
        header: '@@ -1,2 +1,4 @@',
        oldStart: 1,
        oldLines: 2,
        newStart: 1,
        newLines: 4,
        lines: [ctx(1), add(2), add(3), ctx(4)],
      },
      {
        header: '@@ -20,2 +22,3 @@',
        oldStart: 20,
        oldLines: 2,
        newStart: 22,
        newLines: 3,
        lines: [ctx(22), add(23), ctx(24)],
      },
    ],
  };
}

describe('diff keyboard', () => {
  function setup(view: 'unified' | 'split' = 'unified') {
    const actions: DiffViewerActions = { setStaged: vi.fn(), discardLines: vi.fn() };
    const r = render(DiffViewer, { props: { diff: twoHunkDiff(), actions, view } });
    const focused = () => document.activeElement as HTMLElement;
    const start = r.container.querySelector('tr[tabindex="0"]') as HTMLElement;
    start.focus();
    return { actions, focused, ...r };
  }

  it('starts on the first change; ] and [ jump between hunks', async () => {
    const { focused } = setup();
    expect(focused().dataset.navKey).toBe('0:1');
    await fireEvent.keyDown(focused(), { key: ']' });
    expect(focused().dataset.navKey).toBe('1:1');
    await fireEvent.keyDown(focused(), { key: '[' });
    expect(focused().dataset.navKey).toBe('0:1');
  });

  it('⇧Space stages the whole hunk under the cursor', async () => {
    const { actions, focused } = setup();
    await fireEvent.keyDown(focused(), { key: ' ', shiftKey: true });
    expect(actions.setStaged).toHaveBeenCalledWith([{ hunk: 0, lines: [1, 2] }]);
  });

  it('h is left for the History panel key', async () => {
    const { actions, focused } = setup();
    const e = new KeyboardEvent('keydown', { key: 'h', bubbles: true, cancelable: true });
    focused().dispatchEvent(e);
    expect(e.defaultPrevented).toBe(false);
    expect(actions.setStaged).not.toHaveBeenCalled();
  });

  it('⇧↓ selects a range and Space stages every change in it', async () => {
    const { actions, focused, container } = setup();
    await fireEvent.keyDown(focused(), { key: 'ArrowDown', shiftKey: true });
    expect(container.querySelectorAll('.line-row.in-range')).toHaveLength(2);
    await fireEvent.keyDown(focused(), { key: ' ' });
    expect(actions.setStaged).toHaveBeenCalledWith([{ hunk: 0, lines: [1, 2] }]);
  });

  it('Esc clears a range first', async () => {
    const { focused, container } = setup();
    await fireEvent.keyDown(focused(), { key: 'ArrowDown', shiftKey: true });
    await fireEvent.keyDown(focused(), { key: 'Escape' });
    expect(container.querySelectorAll('.line-row.in-range')).toHaveLength(0);
  });

  it('split view rows are navigable and Space stages the row', async () => {
    const { actions, focused } = setup('split');
    expect(focused().dataset.navKey).toBe('0:r1');
    await fireEvent.keyDown(focused(), { key: ' ' });
    expect(actions.setStaged).toHaveBeenCalledWith([{ hunk: 0, lines: [1] }]);
    await fireEvent.keyDown(focused(), { key: 'ArrowDown' });
    expect(focused().dataset.navKey).toBe('0:r2');
  });
});

describe('mayGrabFocus', () => {
  it('views that appear do not pull focus out of a text field', async () => {
    const { mayGrabFocus } = await import('$lib/util/listNav');
    const input = document.createElement('input');
    document.body.appendChild(input);
    input.focus();
    expect(mayGrabFocus()).toBe(false);
    input.blur();
    expect(mayGrabFocus()).toBe(true);
    input.remove();
  });
});

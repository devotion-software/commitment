/**
 * UI tests for GitHub Desktop-style staging in the diff viewer: the line-number
 * gutter is the staging control (click, drag, hunk handle), lines carry no
 * separate click-to-select, and discard lives in the right-click menu.
 */
import { tick } from 'svelte';
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, within } from '@testing-library/svelte';
import type { DiffViewerActions, FileDiff } from '$lib/types';
import DiffViewer from '$lib/components/DiffViewer.svelte';
import { usePreferences } from '$lib/stores/preferences.svelte';

function fileDiff(staged: boolean[] = [false, false, false]): FileDiff {
  return {
    path: 'src/app.ts',
    oldPath: null,
    status: 'modified',
    binary: false,
    hunks: [
      {
        header: '@@ -1,3 +1,4 @@',
        oldStart: 1,
        oldLines: 3,
        newStart: 1,
        newLines: 4,
        lines: [
          { kind: 'context', oldLineno: 1, newLineno: 1, content: 'keep\n', staged: false },
          { kind: 'deletion', oldLineno: 2, newLineno: null, content: 'old\n', staged: staged[0] },
          { kind: 'addition', oldLineno: null, newLineno: 2, content: 'new\n', staged: staged[1] },
          { kind: 'addition', oldLineno: null, newLineno: 3, content: 'more\n', staged: staged[2] },
        ],
      },
    ],
  };
}

function setup(staged?: boolean[]) {
  const actions: DiffViewerActions = { setStaged: vi.fn(), discardLines: vi.fn() };
  const r = render(DiffViewer, { props: { diff: fileDiff(staged), actions } });
  return { actions, ...r };
}

describe('Diff viewer gutter staging', () => {
  beforeEach(() => vi.clearAllMocks());

  it('renders a gutter control for each changed line only', () => {
    setup();
    const gutters = screen.getAllByRole('checkbox', { name: /line/ });
    expect(gutters).toHaveLength(3);
    expect(gutters.every((g) => g.getAttribute('aria-checked') === 'false')).toBe(true);
  });

  it('clicking a gutter stages just that line', async () => {
    const { actions } = setup();
    const gutter = screen.getByRole('checkbox', { name: 'Stage added line 2' });
    await fireEvent.pointerDown(gutter, { button: 0 });
    await fireEvent.pointerUp(window);
    expect(actions.setStaged).toHaveBeenCalledWith([{ hunk: 0, lines: [2] }]);
  });

  it('a staged gutter is marked staged with a check and clicking unstages it', async () => {
    const { actions } = setup([true, true, false]);
    const gutter = screen.getAllByRole('checkbox', { name: /line/, checked: true })[1];
    expect(gutter).toHaveClass('staged');
    expect(gutter.querySelector('.mark svg')).not.toBeNull();
    await fireEvent.pointerDown(gutter, { button: 0 });
    await fireEvent.pointerUp(window);
    // Line 1 (the deletion) stays staged; line 2 is unstaged.
    expect(actions.setStaged).toHaveBeenCalledWith([{ hunk: 0, lines: [1] }]);
  });

  it('dragging down the gutter stages a run of lines in one update', async () => {
    const { actions } = setup();
    const [first, second, third] = screen.getAllByRole('checkbox', { name: /line/ });
    await fireEvent.pointerDown(first, { button: 0 });
    await fireEvent.pointerEnter(second);
    await fireEvent.pointerEnter(third);
    // The drag previews before it is applied.
    expect(third).toHaveAttribute('aria-checked', 'true');
    expect(actions.setStaged).not.toHaveBeenCalled();
    await fireEvent.pointerUp(window);
    expect(actions.setStaged).toHaveBeenCalledTimes(1);
    expect(actions.setStaged).toHaveBeenCalledWith([{ hunk: 0, lines: [1, 2, 3] }]);
  });

  it('the hunk row has a tri-state checkbox and a count, and no hunk buttons', async () => {
    const { actions, container } = setup([true, false, false]);
    const bar = container.querySelector('.hunk-bar') as HTMLElement;
    const hunk = within(bar).getByRole('checkbox', { name: 'Stage all changes in hunk 1' });
    expect(hunk).toHaveAttribute('aria-checked', 'mixed');
    expect(bar).toHaveTextContent('1 of 3 lines staged');
    await fireEvent.click(hunk);
    expect(actions.setStaged).toHaveBeenCalledWith([{ hunk: 0, lines: [1, 2, 3] }]);
    expect(within(bar).queryByRole('button', { name: /Stage hunk/ })).toBeNull();
  });

  it('a fully staged hunk shows a ticked checkbox', () => {
    const { container } = setup([true, true, true]);
    const bar = container.querySelector('.hunk-bar') as HTMLElement;
    expect(within(bar).getByRole('checkbox')).toHaveAttribute('aria-checked', 'true');
  });

  it('S and U stage and unstage the hunk under the cursor', async () => {
    const { actions, container } = setup([true, false, false]);
    const viewer = container.querySelector('.diff-viewer') as HTMLElement;
    await fireEvent.keyDown(viewer, { key: 's' });
    expect(actions.setStaged).toHaveBeenLastCalledWith([{ hunk: 0, lines: [1, 2, 3] }]);
    await fireEvent.keyDown(viewer, { key: 'u' });
    expect(actions.setStaged).toHaveBeenLastCalledWith([]);
  });

  it('changed lines that are not staged are drawn faded', () => {
    const { container } = setup([true, false, false]);
    const rows = container.querySelectorAll('.line-row');
    expect(rows[0]).not.toHaveClass('unstaged'); // context
    expect(rows[1]).not.toHaveClass('unstaged'); // staged deletion
    expect(rows[2]).toHaveClass('unstaged');
    expect(rows[3]).toHaveClass('unstaged');
  });

  it('⇧-click on a gutter stages every change from the cursor to there', async () => {
    const { actions } = setup();
    // The cursor starts on the first change (the deletion).
    const last = screen.getByRole('checkbox', { name: 'Stage added line 3' });
    await fireEvent.pointerDown(last, { button: 0, shiftKey: true });
    expect(actions.setStaged).toHaveBeenCalledWith([{ hunk: 0, lines: [1, 2, 3] }]);
  });

  it('as the Changes panel: path, staged-lines count and Close (Esc); no Split button', async () => {
    const onClose = vi.fn();
    const actions: DiffViewerActions = { setStaged: vi.fn(), discardLines: vi.fn() };
    const { container } = render(DiffViewer, {
      props: { diff: fileDiff([true, false, false]), actions, onClose },
    });
    const head = container.querySelector('.panel-head') as HTMLElement;
    expect(head).toHaveTextContent('src/app.ts');
    expect(head).toHaveTextContent('1 of 3 changed lines staged');
    expect(within(head).queryByRole('button', { name: /Split|Unified/ })).toBeNull();
    await fireEvent.click(within(head).getByRole('button', { name: /Close/ }));
    expect(onClose).toHaveBeenCalledTimes(1);
    await fireEvent.keyDown(container.querySelector('.diff-viewer') as HTMLElement, {
      key: 'Escape',
    });
    expect(onClose).toHaveBeenCalledTimes(2);
    expect(screen.getByLabelText('Diff panel keys')).toHaveTextContent('Stage / unstage hunk');
  });

  it('clicking the code does nothing, so text can be selected normally', async () => {
    const { actions, container } = setup();
    const code = container.querySelector('.line-row.addition .line') as HTMLElement;
    await fireEvent.click(code);
    expect(actions.setStaged).not.toHaveBeenCalled();
    expect(container.querySelector('.selected')).toBeNull();
  });

  it('right-click → Discard line asks first, then discards that line', async () => {
    const { actions, container } = setup();
    const row = container.querySelectorAll('.line-row')[2] as HTMLElement;
    await fireEvent.contextMenu(row);
    await fireEvent.click(screen.getByRole('menuitem', { name: /^Discard line/ }));
    const dialog = screen.getByRole('dialog');
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Discard' }));
    expect(actions.discardLines).toHaveBeenCalledWith([{ hunk: 0, lines: [2] }]);
  });

  it('⌘⌫ discards the line under the cursor, a ⇧-range, or (⌘⇧⌫) the hunk', async () => {
    const { actions, container } = setup();
    const viewer = container.querySelector('.diff-viewer') as HTMLElement;
    const confirm = async () =>
      fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Discard' }));
    // A plain ⌫ does nothing.
    await fireEvent.keyDown(viewer, { key: 'Backspace' });
    expect(screen.queryByRole('dialog')).toBeNull();
    // The cursor starts on the first change (the deletion).
    await fireEvent.keyDown(viewer, { key: 'Backspace', metaKey: true });
    expect(screen.getByRole('dialog')).toHaveTextContent('Discard this line?');
    await confirm();
    expect(actions.discardLines).toHaveBeenLastCalledWith([{ hunk: 0, lines: [1] }]);
    // ⇧↓ ⇧↓ then ⌫: the three changed lines.
    await fireEvent.keyDown(viewer, { key: 'ArrowDown', shiftKey: true });
    await fireEvent.keyDown(viewer, { key: 'ArrowDown', shiftKey: true });
    await fireEvent.keyDown(viewer, { key: 'Backspace', shiftKey: true, metaKey: true });
    expect(screen.getByRole('dialog')).toHaveTextContent('Discard these 3 changed lines?');
    await confirm();
    expect(actions.discardLines).toHaveBeenLastCalledWith([{ hunk: 0, lines: [1, 2, 3] }]);
    // ⇧⌫ with no range: the hunk.
    await fireEvent.keyDown(viewer, { key: 'Escape' });
    await fireEvent.keyDown(viewer, { key: 'Backspace', shiftKey: true, metaKey: true });
    expect(screen.getByRole('dialog')).toHaveTextContent('the 3 changed lines in this hunk');
  });

  it("a hunk's Discard button discards the hunk", async () => {
    const { actions } = setup();
    await fireEvent.click(screen.getByRole('button', { name: 'Discard hunk 1' }));
    await fireEvent.click(
      within(screen.getByRole('dialog')).getByRole('button', { name: 'Discard' }),
    );
    expect(actions.discardLines).toHaveBeenCalledWith([{ hunk: 0, lines: [1, 2, 3] }]);
  });

  it('right-click inside a ⇧-range offers to discard the whole range', async () => {
    const { actions, container } = setup();
    const viewer = container.querySelector('.diff-viewer') as HTMLElement;
    await fireEvent.keyDown(viewer, { key: 'ArrowDown', shiftKey: true });
    const row = container.querySelectorAll('.line-row')[2] as HTMLElement;
    await fireEvent.contextMenu(row);
    expect(screen.queryByRole('menuitem', { name: /^Discard line/ })).toBeNull();
    await fireEvent.click(screen.getByRole('menuitem', { name: /^Discard 2 selected lines/ }));
    await fireEvent.click(
      within(screen.getByRole('dialog')).getByRole('button', { name: 'Discard' }),
    );
    expect(actions.discardLines).toHaveBeenCalledWith([{ hunk: 0, lines: [1, 2] }]);
  });

  it('read-only diffs show plain line numbers with no staging controls', () => {
    render(DiffViewer, { props: { diff: fileDiff(), actions: null } });
    expect(screen.queryAllByRole('checkbox')).toHaveLength(0);
    expect(screen.queryByRole('checkbox', { name: /hunk/ })).toBeNull();
  });

  it('shows the new state at once and holds it until the request finishes (no flicker)', async () => {
    let finish!: () => void;
    const setStaged = vi.fn(() => new Promise<void>((r) => (finish = r)));
    render(DiffViewer, {
      props: { diff: fileDiff(), actions: { setStaged, discardLines: vi.fn() } },
    });
    const gutter = screen.getByRole('checkbox', { name: 'Stage added line 2' });
    await fireEvent.pointerDown(gutter, { button: 0 });
    await fireEvent.pointerUp(window);
    // Still in flight: the gutter already reads as staged.
    expect(gutter).toHaveAttribute('aria-checked', 'true');
    finish();
    await Promise.resolve();
    await Promise.resolve();
    // Done: the (unchanged, in this test) diff is authoritative again.
    await vi.waitFor(() => expect(gutter).toHaveAttribute('aria-checked', 'false'));
  });

  it('a second click while the first is in flight builds on it', async () => {
    const setStaged = vi.fn(() => new Promise<void>(() => {}));
    render(DiffViewer, {
      props: { diff: fileDiff(), actions: { setStaged, discardLines: vi.fn() } },
    });
    const [, second, third] = screen.getAllByRole('checkbox', { name: /line/ });
    await fireEvent.pointerDown(second, { button: 0 });
    await fireEvent.pointerUp(window);
    await fireEvent.pointerDown(third, { button: 0 });
    await fireEvent.pointerUp(window);
    expect(setStaged).toHaveBeenLastCalledWith([{ hunk: 0, lines: [2, 3] }]);
  });

  it('shows + and − in the gutter, leaving the code column as just code', () => {
    const { container } = setup();
    const added = container.querySelectorAll('.line-row.addition')[0] as HTMLElement;
    expect(added.querySelector('.gutter .sgn')).toHaveTextContent('+');
    expect(added.querySelector('.line')?.textContent).toBe('new');
    const removed = container.querySelector('.line-row.deletion') as HTMLElement;
    expect(removed.querySelector('.gutter .sgn')).toHaveTextContent('-');
  });

  it('continues the gutter below a short diff with a filler', () => {
    const { container } = setup();
    expect(container.querySelector('.diff-fill .gutter')).not.toBeNull();
  });

  it('sizes the line-number columns to the widest number in the file', () => {
    const { container } = setup();
    const viewer = container.querySelector('.diff-viewer') as HTMLElement;
    // Line numbers here are single digits; the minimum is two.
    expect(viewer.style.getPropertyValue('--digits')).toBe('2');
  });

  it('a read-only diff keeps a plain @@ header at the left edge', () => {
    render(DiffViewer, { props: { diff: fileDiff() } });
    const bar = document.querySelector('.hunk-bar') as HTMLElement;
    expect(bar.firstElementChild).toHaveClass('hunk-title');
    expect(bar).toHaveTextContent('@@ -1,3 +1,4 @@');
  });

  describe('long lines', () => {
    it('wrap by default, or stay on one line to scroll sideways', async () => {
      const prefs = usePreferences();
      const { container } = render(DiffViewer, { props: { diff: fileDiff() } });
      const viewer = container.querySelector('.diff-viewer')!;
      expect(viewer).not.toHaveClass('no-wrap');
      prefs.current.diffLongLines = 'scroll';
      await tick();
      expect(viewer).toHaveClass('no-wrap');
      prefs.current.diffLongLines = 'wrap';
    });

    it('keeps the sideways scroll when the same file reloads, not for another file', async () => {
      const prefs = usePreferences();
      prefs.current.diffLongLines = 'scroll';
      // jsdom has no layout: give every line cell 400px of overflow.
      const sw = vi.spyOn(HTMLElement.prototype, 'scrollWidth', 'get').mockReturnValue(500);
      const cw = vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockReturnValue(100);
      try {
        const { container, rerender } = render(DiffViewer, { props: { diff: fileDiff() } });
        const viewer = container.querySelector('.diff-viewer') as HTMLElement;
        await fireEvent.wheel(viewer, { deltaX: 60, deltaY: 0 });
        expect(viewer.style.getPropertyValue('--sx-new')).toBe('60px');
        // A reload (watcher event, staging a line) is a new object for the same path.
        await rerender({ diff: fileDiff([true, false, false]) });
        expect(viewer.style.getPropertyValue('--sx-new')).toBe('60px');
        await rerender({ diff: { ...fileDiff(), path: 'src/other.ts' } });
        expect(viewer.style.getPropertyValue('--sx-new')).toBe('0px');
      } finally {
        sw.mockRestore();
        cw.mockRestore();
        prefs.current.diffLongLines = 'wrap';
      }
    });
  });

  describe('Diff viewer line numbers', () => {
    it('a new or deleted file has one line-number column, not an empty one beside it', () => {
      const lines = (kind: 'addition' | 'deletion') => ({
        path: 'src/x.ts',
        oldPath: null,
        status: kind === 'addition' ? ('new' as const) : ('deleted' as const),
        binary: false,
        hunks: [
          {
            header: '@@ @@',
            oldStart: 0,
            oldLines: 0,
            newStart: 1,
            newLines: 1,
            lines: [
              {
                kind,
                oldLineno: kind === 'deletion' ? 1 : null,
                newLineno: kind === 'addition' ? 1 : null,
                content: 'x\n',
                staged: false,
              },
            ],
          },
        ],
      });
      const added = render(DiffViewer, { props: { diff: lines('addition') } });
      let row = added.container.querySelector('.line-row .gutter')!;
      expect(row).toHaveClass('gutter--new');
      expect(row.querySelectorAll('.no')).toHaveLength(1);
      added.unmount();
      const removed = render(DiffViewer, { props: { diff: lines('deletion') } });
      row = removed.container.querySelector('.line-row .gutter')!;
      expect(row).toHaveClass('gutter--old');
      removed.unmount();
      const changed = render(DiffViewer, { props: { diff: fileDiff() } });
      expect(changed.container.querySelector('.line-row .gutter')).toHaveClass('gutter--both');
    });
  });
});

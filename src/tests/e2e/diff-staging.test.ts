/**
 * UI tests for GitHub Desktop-style staging in the diff viewer: the line-number
 * gutter is the staging control (click, drag, hunk handle), lines carry no
 * separate click-to-select, and discard lives in the right-click menu.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, within } from '@testing-library/svelte';
import type { DiffViewerActions, FileDiff } from '$lib/types';
import DiffViewer from '$lib/components/DiffViewer.svelte';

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

  it('the hunk column (left of the line ticks) toggles every changed line', async () => {
    const { actions, container } = setup([true, false, false]);
    const hunk = screen.getByRole('checkbox', { name: 'Stage all changes in hunk 1' });
    expect(hunk).toHaveAttribute('aria-checked', 'mixed');
    // It sits before the first line's gutter and spans the whole hunk.
    const firstRow = container.querySelector('.line-row') as HTMLElement;
    expect(firstRow.firstElementChild).toBe(hunk);
    expect(hunk).toHaveAttribute('rowspan', '4');
    await fireEvent.pointerDown(hunk, { button: 0 });
    expect(actions.setStaged).toHaveBeenCalledWith([{ hunk: 0, lines: [1, 2, 3] }]);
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
    await fireEvent.click(screen.getByRole('menuitem', { name: 'Discard line' }));
    const dialog = screen.getByRole('dialog');
    await fireEvent.click(within(dialog).getByRole('button', { name: 'Discard' }));
    expect(actions.discardLines).toHaveBeenCalledWith([{ hunk: 0, lines: [2] }]);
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

  it('puts the @@ header at the left edge, with no gutter-width spacer', () => {
    const { container } = setup();
    const bar = container.querySelector('.hunk-bar') as HTMLElement;
    expect(bar.firstElementChild).toHaveClass('hunk-title');
    expect(bar).toHaveTextContent('@@ -1,3 +1,4 @@');
  });
});

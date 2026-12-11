/**
 * The diff viewer's code: syntax colours (a comment over several lines stays
 * a comment), and a wholly new or deleted file drawn without green or red on
 * every line.
 */
import { describe, it, expect } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';
import { highlightBlock } from '$lib/highlight';
import type { DiffLine, FileDiff } from '$lib/types';
import DiffViewer from '$lib/components/DiffViewer.svelte';

const add = (n: number, content: string): DiffLine => ({
  kind: 'addition',
  oldLineno: null,
  newLineno: n,
  content: content + '\n',
  staged: false,
});

function diff(status: FileDiff['status']): FileDiff {
  const lines = ['<?php', '/**', ' * Checks the loan.', ' */', 'class LoanRule {}'];
  return {
    path: 'app/LoanRule.php',
    oldPath: null,
    status,
    binary: false,
    hunks: [
      {
        header: '@@ -0,0 +1,5 @@',
        oldStart: 0,
        oldLines: 0,
        newStart: 1,
        newLines: 5,
        lines: lines.map((l, i) => add(i + 1, l)),
      },
    ],
  };
}

describe('Diff viewer code', () => {
  it('highlights PHP, keeping a doc comment coloured on every line', () => {
    const { container } = render(DiffViewer, { props: { diff: diff('modified') } });
    const cell = (text: string) =>
      Array.from(container.querySelectorAll('td.line')).find((td) => td.textContent === text)!;
    expect(cell(' * Checks the loan.').querySelector('.hljs-comment')).not.toBeNull();
    expect(cell(' */').querySelector('.hljs-comment')).not.toBeNull();
    expect(cell('class LoanRule {}').querySelector('.hljs-keyword')).not.toBeNull();
    expect(container.querySelector('.diff-viewer')).not.toHaveClass('whole-file');
  });

  it('marks a new file as one, to be drawn plain', () => {
    const { container } = render(DiffViewer, {
      props: { diff: diff('new'), showHeader: true },
    });
    expect(container.querySelector('.diff-viewer')).toHaveClass('whole-file');
    expect(screen.getByText('New file')).toBeInTheDocument();
  });

  it('draws a huge diff 2,000 lines at a time, with Show more and Show all', async () => {
    const lines = Array.from({ length: 5000 }, (_, i) => add(i + 1, `line ${i}`));
    const big: FileDiff = {
      ...diff('modified'),
      path: 'data.txt',
      hunks: [
        {
          header: '@@ -0,0 +1,3000 @@',
          oldStart: 0,
          oldLines: 0,
          newStart: 1,
          newLines: 3000,
          lines: lines.slice(0, 3000),
        },
        {
          header: '@@ -9,0 +9,2000 @@',
          oldStart: 9,
          oldLines: 0,
          newStart: 9,
          newLines: 2000,
          lines: lines.slice(3000),
        },
      ],
    };
    const { container } = render(DiffViewer, { props: { diff: big } });
    const rows = () => container.querySelectorAll('.hunks tr.line-row').length;
    expect(rows()).toBe(2000);
    // The second hunk isn't drawn at all yet.
    expect(container.querySelectorAll('.hunk')).toHaveLength(1);
    expect(screen.getByText('3,000 more lines not shown yet.')).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: 'Show more' }));
    expect(rows()).toBe(5000);
    expect(screen.queryByRole('button', { name: 'Show all' })).toBeNull();
  });

  it('keeps recently used highlighting', () => {
    const a = highlightBlock(['const a = 1;'], 'javascript');
    expect(highlightBlock(['const a = 1;'], 'javascript')).toBe(a);
  });
});

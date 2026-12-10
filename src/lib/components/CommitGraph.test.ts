import { describe, it, expect, vi, afterEach } from 'vitest';
import { render, fireEvent } from '@testing-library/svelte';
import type { CommitGraph as Graph, GraphCommit, RefLabel } from '$lib/types';
import CommitGraph from './CommitGraph.svelte';
import { hideTooltip } from '$lib/actions/tooltip';

const commit = (
  oid: string,
  parents: string[],
  refs: RefLabel[] = [],
  column = 0,
): GraphCommit => ({
  oid,
  shortOid: oid,
  summary: oid,
  author: 'a',
  authorEmail: 'a@x',
  timestamp: 0,
  parents,
  column,
  refs,
});

// main: m2 → m1; feature: f1 (column 1) off m1.
const graph: Graph = {
  commits: [
    commit('m2', ['m1'], [{ name: 'main', kind: 'localBranch' }]),
    commit('f1', ['m1'], [{ name: 'feature', kind: 'localBranch' }], 1),
    commit('m1', []),
  ],
  edges: [
    { fromRow: 0, fromColumn: 0, toRow: 2, toColumn: 0 },
    { fromRow: 1, fromColumn: 1, toRow: 2, toColumn: 0 },
  ],
  columns: 2,
} as Graph;

describe('CommitGraph', () => {
  afterEach(() => {
    hideTooltip();
    vi.useRealTimers();
  });

  it("hovering a line names its branch in the app's tooltip, fades the rest and draws it on top", async () => {
    vi.useFakeTimers();
    const { container } = render(CommitGraph, { props: { graph, rowHeight: 28, base: 'main' } });
    expect(container.querySelector('title')).toBeNull();
    const hit = container.querySelector<SVGPathElement>('.hit[data-branch="feature"]')!;
    await fireEvent.pointerOver(hit, { clientX: 20, clientY: 40 });
    vi.advanceTimersByTime(500);
    const tip = document.querySelector<HTMLElement>('.app-tooltip')!;
    expect(tip.hidden).toBe(false);
    expect(tip.textContent).toBe('feature');

    const lines = container.querySelectorAll('.line');
    expect(lines[0].classList.contains('faded')).toBe(true); // main's line
    expect(lines[1].classList.contains('faded')).toBe(false);
    const front = container.querySelector('.front')!;
    expect(front.querySelectorAll('path')).toHaveLength(1);
    // Drawn after the faded lines and dots, so it's in front of them.
    const order = [...container.querySelector('svg')!.children];
    expect(order.indexOf(front)).toBeGreaterThan(
      order.indexOf(container.querySelectorAll('.dot')[2]),
    );

    await fireEvent.pointerOut(hit);
    expect(tip.hidden).toBe(true);
    expect(container.querySelector('.front')).toBeNull();
    expect(container.querySelector('.faded')).toBeNull();
  });
});

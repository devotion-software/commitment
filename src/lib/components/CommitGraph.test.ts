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
    const hit = container.querySelector<SVGPathElement>('.hit[data-chain="1"]')!;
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

  it("a branch's fork line keeps to its own lane and colour until just above where it forked", () => {
    // f1 (column 1) forked off m1, three rows down in column 0.
    const g = {
      commits: [
        commit('m3', ['m2'], [{ name: 'main', kind: 'localBranch' }]),
        commit('f1', ['m1'], [{ name: 'feature', kind: 'localBranch' }], 1),
        commit('m2', ['m1']),
        commit('m1', []),
      ],
      edges: [
        { fromRow: 0, fromColumn: 0, toRow: 2, toColumn: 0 },
        { fromRow: 1, fromColumn: 1, toRow: 3, toColumn: 0 },
        { fromRow: 2, fromColumn: 0, toRow: 3, toColumn: 0 },
      ],
      columns: 2,
    } as Graph;
    const { container } = render(CommitGraph, {
      props: { graph: g, rowHeight: 20, colWidth: 10, base: 'main' },
    });
    const fork = container.querySelectorAll('.line')[1];
    // Down column 1 (x 15) to the row above m1 (y 50), then into column 0.
    expect(fork.getAttribute('d')).toMatch(/^M 15 30 L 15 50 C 15 60, 5 60, 5 70$/);
    expect(fork.getAttribute('stroke')).toBe('var(--color-graph-line-2)');
    expect(container.querySelectorAll('.hit')[1].getAttribute('data-chain')).toBe('1');
  });
});

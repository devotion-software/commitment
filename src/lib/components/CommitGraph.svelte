<script lang="ts">
  import type { CommitGraph } from '$lib/types';
  import { graphChains, isFirstParentEdge } from '$lib/util/graphBranches';
  import { hideTooltip, showTooltipAt } from '$lib/actions/tooltip';

  let {
    graph,
    rowHeight,
    colWidth = 14,
    base = null,
    rows = null,
  }: {
    graph: CommitGraph;
    rowHeight: number;
    colWidth?: number;
    /** The base branch (main), which claims its line first. */
    base?: string | null;
    /** The rows on screen, [first, end): only lines and dots that reach them
     *  are drawn. All of them when null. */
    rows?: [number, number] | null;
  } = $props();

  /** Which branch (chain of first parents) each line and dot is on, and
   *  each branch's name, shown when you hover it. */
  const chains = $derived(graphChains(graph, base));
  const firstParent = $derived(graph.edges.map((_, i) => isFirstParentEdge(graph, i)));

  /** The branch under the pointer: its lines and dots are drawn on top and
   *  the rest fade, so its path stands out. */
  let hovered = $state<number | null>(null);
  // Only the lines' hit targets take the pointer; their events bubble here.
  function onPointer(e: PointerEvent) {
    const chain = (e.target as Element).getAttribute?.('data-chain');
    if (chain === null || chain === undefined) return;
    const id = Number(chain);
    hovered = id;
    showTooltipAt(chains.labels[id], e.clientX, e.clientY);
  }
  function onPointerOut(e: PointerEvent) {
    const to = e.relatedTarget as Element | null;
    if (to?.hasAttribute?.('data-chain')) return; // straight onto another line
    hovered = null;
    hideTooltip();
  }
  /** Each edge's path, computed once for both the line and its hover target. */
  const paths = $derived(
    graph.edges.map((e, i) =>
      edgePath(e.fromRow, e.fromColumn, e.toRow, e.toColumn, firstParent[i]),
    ),
  );
  /** The edges that cross the rows on screen, and the commits on them. */
  const visibleEdges = $derived.by(() => {
    const all = graph.edges.map((_, i) => i);
    if (!rows) return all;
    const [start, end] = rows;
    return all.filter((i) => {
      const e = graph.edges[i];
      return Math.min(e.fromRow, e.toRow) < end && Math.max(e.fromRow, e.toRow) >= start;
    });
  });
  const visibleRows = $derived.by(() => {
    const [start, end] = rows ?? [0, graph.commits.length];
    return graph.commits.slice(start, end).map((commit, j) => ({ commit, row: start + j }));
  });

  /** The lane an edge runs down: its child's for a first parent (it joins
   *  the parent's lane only at the end), the parent's for a merge line. */
  const edgeColor = (i: number) =>
    laneColor(firstParent[i] ? graph.edges[i].fromColumn : graph.edges[i].toColumn);

  /** The graph sits over the rows; a click on a line still picks the row. */
  function passClick(e: MouseEvent) {
    const row = document
      .elementsFromPoint(e.clientX, e.clientY)
      .find((el) => el.matches('[data-nav-index]')) as HTMLElement | undefined;
    row?.click();
  }

  const width = $derived((graph.columns + 1) * colWidth);
  const height = $derived(graph.commits.length * rowHeight);

  function x(col: number): number {
    return col * colWidth + colWidth / 2;
  }
  function y(row: number): number {
    return row * rowHeight + rowHeight / 2;
  }
  function laneColor(col: number): string {
    return `var(--color-graph-line-${(col % 8) + 1})`;
  }

  /** A smooth path from a commit to a parent, bending within one row where
   *  the lane changes: a first-parent line keeps to its own lane and bends
   *  into the parent's just above it (where the branch forked off); a merge
   *  line bends just below the merge, into the lane kept for the merged-in
   *  parent. So no line runs down another branch's lane. */
  function edgePath(
    fromRow: number,
    fromCol: number,
    toRow: number,
    toCol: number,
    first: boolean,
  ): string {
    const x1 = x(fromCol);
    const y1 = y(fromRow);
    const x2 = x(toCol);
    const y2 = y(toRow);
    if (x1 === x2) return `M ${x1} ${y1} L ${x2} ${y2}`;
    if (first && toRow - fromRow > 1) {
      const bendY = y2 - rowHeight;
      return `M ${x1} ${y1} L ${x1} ${bendY} C ${x1} ${y2 - rowHeight / 2}, ${x2} ${y2 - rowHeight / 2}, ${x2} ${y2}`;
    }
    if (!first && toRow - fromRow > 1) {
      const bendY = y1 + rowHeight;
      return `M ${x1} ${y1} C ${x1} ${y1 + rowHeight / 2}, ${x2} ${y1 + rowHeight / 2}, ${x2} ${bendY} L ${x2} ${y2}`;
    }
    const midY = (y1 + y2) / 2;
    return `M ${x1} ${y1} C ${x1} ${midY}, ${x2} ${midY}, ${x2} ${y2}`;
  }
</script>

<svg
  class="graph"
  class:hovering={hovered !== null}
  {width}
  {height}
  viewBox={`0 0 ${width} ${height}`}
  role="presentation"
  aria-hidden="true"
  onclick={passClick}
  onpointerover={onPointer}
  onpointermove={onPointer}
  onpointerout={onPointerOut}
>
  {#each visibleEdges as i (i)}
    <path
      class="line"
      class:faded={hovered !== null && chains.edgeChain[i] !== hovered}
      d={paths[i]}
      fill="none"
      stroke={edgeColor(i)}
      stroke-width="1.5"
    />
  {/each}
  {#each visibleRows as { commit, row } (commit.oid)}
    <circle
      class="dot"
      class:faded={hovered !== null && chains.commitChain.get(commit.oid) !== hovered}
      cx={x(commit.column)}
      cy={y(row)}
      r="4"
      fill={laneColor(commit.column)}
      stroke="var(--color-bg-primary)"
      stroke-width="1.5"
    />
  {/each}
  <!-- The hovered branch again, on top of everything else. -->
  {#if hovered !== null}
    <g class="front">
      {#each visibleEdges as i (i)}
        {#if chains.edgeChain[i] === hovered}
          <path d={paths[i]} fill="none" stroke={edgeColor(i)} stroke-width="2.5" />
        {/if}
      {/each}
      {#each visibleRows as { commit, row } (commit.oid)}
        {#if chains.commitChain.get(commit.oid) === hovered}
          <circle
            cx={x(commit.column)}
            cy={y(row)}
            r="4.5"
            fill={laneColor(commit.column)}
            stroke="var(--color-bg-primary)"
            stroke-width="1.5"
          />
        {/if}
      {/each}
    </g>
  {/if}
  <!-- Wider invisible copies of the lines: easy to hover, and they name the
       branch. Drawn over the dots so the label wins where they meet. -->
  {#each visibleEdges as i (i)}
    {#if chains.edgeChain[i] >= 0}
      <path
        class="hit"
        data-chain={chains.edgeChain[i]}
        d={paths[i]}
        fill="none"
        stroke="transparent"
        stroke-width="8"
      />
    {/if}
  {/each}
</svg>

<style>
  .graph {
    display: block;
    flex-shrink: 0;
  }
  .line,
  .dot {
    transition: opacity var(--duration-state, 120ms) var(--ease-out, ease-out);
  }
  .faded {
    opacity: 0.2;
  }
  .front {
    pointer-events: none;
  }
  /* The layer ignores the pointer except on the lines themselves. */
  .hit {
    pointer-events: stroke;
  }
</style>

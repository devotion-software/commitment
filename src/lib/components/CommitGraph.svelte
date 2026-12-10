<script lang="ts">
  import type { CommitGraph } from '$lib/types';
  import { commitBranches, edgeBranches } from '$lib/util/graphBranches';
  import { hideTooltip, showTooltipAt } from '$lib/actions/tooltip';

  let {
    graph,
    rowHeight,
    colWidth = 14,
    base = null,
  }: {
    graph: CommitGraph;
    rowHeight: number;
    colWidth?: number;
    /** The base branch (main), which claims its line first. */
    base?: string | null;
  } = $props();

  /** The branch each line is for, shown when you hover it. */
  const branches = $derived(edgeBranches(graph, base));
  /** The branch each commit's dot is on. */
  const dotBranches = $derived(commitBranches(graph.commits, base));

  /** The branch under the pointer: its lines and dots are drawn on top and
   *  the rest fade, so its path stands out. */
  let hovered = $state<string | null>(null);
  // Only the lines' hit targets take the pointer; their events bubble here.
  function onPointer(e: PointerEvent) {
    const branch = (e.target as Element).getAttribute?.('data-branch');
    if (branch) {
      hovered = branch;
      showTooltipAt(branch, e.clientX, e.clientY);
    }
  }
  function onPointerOut(e: PointerEvent) {
    const to = e.relatedTarget as Element | null;
    if (to?.getAttribute?.('data-branch')) return; // straight onto another line
    hovered = null;
    hideTooltip();
  }
  /** Each edge's path, computed once for both the line and its hover target. */
  const paths = $derived(
    graph.edges.map((e) => edgePath(e.fromRow, e.fromColumn, e.toRow, e.toColumn)),
  );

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

  /** A smooth path from a commit to a parent, bending at the row boundary. */
  function edgePath(fromRow: number, fromCol: number, toRow: number, toCol: number): string {
    const x1 = x(fromCol);
    const y1 = y(fromRow);
    const x2 = x(toCol);
    const y2 = y(toRow);
    if (x1 === x2) return `M ${x1} ${y1} L ${x2} ${y2}`;
    const midY = y1 + rowHeight / 2;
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
  {#each graph.edges as edge, i (i)}
    <path
      class="line"
      class:faded={hovered !== null && branches[i] !== hovered}
      d={paths[i]}
      fill="none"
      stroke={laneColor(edge.toColumn)}
      stroke-width="1.5"
    />
  {/each}
  {#each graph.commits as commit, row (commit.oid)}
    <circle
      class="dot"
      class:faded={hovered !== null && dotBranches.get(commit.oid) !== hovered}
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
      {#each graph.edges as edge, i (i)}
        {#if branches[i] === hovered}
          <path d={paths[i]} fill="none" stroke={laneColor(edge.toColumn)} stroke-width="2.5" />
        {/if}
      {/each}
      {#each graph.commits as commit, row (commit.oid)}
        {#if dotBranches.get(commit.oid) === hovered}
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
  {#each paths as d, i (i)}
    {#if branches[i]}
      <path
        class="hit"
        data-branch={branches[i]}
        {d}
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

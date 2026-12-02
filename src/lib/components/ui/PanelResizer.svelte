<!--
  PanelResizer — a draggable vertical handle sitting on one edge of a resizable
  panel. Dragging updates the shared panels store (persisted); arrow keys nudge;
  double-click resets to the panel's default width. The parent panel must be
  position: relative for the handle to anchor to its edge.
-->
<script lang="ts">
  import { tick } from 'svelte';
  import { usePanels, PANEL_CONFIG, type PanelKey } from '$lib/stores/panels.svelte';

  interface Props {
    panel: PanelKey;
    /** Which edge of the parent panel the handle sits on, and thus which way a
     *  rightward drag grows the panel. */
    edge: 'left' | 'right';
    /** `inside`: just inside the panel's edge (for panes within a panel).
     *  `border`: centred on a floating panel's outer border, half over the gap,
     *  like Rowmance — the panel must not clip its overflow (wrap its content
     *  in `.panel-clip` instead). */
    placement?: 'inside' | 'border';
    label?: string;
  }

  const { panel, edge, placement = 'inside', label }: Props = $props();
  const panels = usePanels();

  let handle = $state<HTMLDivElement>();

  /** The panel's width as drawn. CSS can cap it below the stored width (a
   *  max-width that leaves the neighbouring pane room, e.g. after the window
   *  shrinks), so drags start from — and stay in step with — this, not the
   *  stored value; otherwise the handle sits dead until the drag makes up the
   *  difference. */
  function drawnWidth(): number | null {
    const w = handle?.parentElement?.getBoundingClientRect().width;
    return w ? Math.round(w) : null;
  }

  /** After a change has rendered, pull the stored width back to what CSS
   *  actually allowed. */
  function syncToDrawn() {
    void tick().then(() => {
      const w = drawnWidth();
      if (w !== null && Math.abs(w - panels.widths[panel]) > 1) panels.set(panel, w);
    });
  }

  let dragging = $state(false);
  let startX = 0;
  let startWidth = 0;
  /** The widest the panel was drawn during this drag, once CSS capped it. */
  let capped = Infinity;

  function onPointerDown(e: PointerEvent) {
    e.preventDefault();
    dragging = true;
    panels.dragging = true;
    startX = e.clientX;
    startWidth = drawnWidth() ?? panels.widths[panel];
    capped = Infinity;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }

  function onPointerMove(e: PointerEvent) {
    if (!dragging) return;
    const delta = e.clientX - startX;
    const next = edge === 'right' ? startWidth + delta : startWidth - delta;
    // Never run past the width CSS will draw, so reversing the drag
    // responds at once.
    panels.set(panel, Math.min(next, capped));
    void tick().then(() => {
      const w = drawnWidth();
      if (w !== null && w < panels.widths[panel] - 1) {
        capped = w;
        panels.set(panel, w);
      }
    });
  }

  function onPointerUp(e: PointerEvent) {
    if (!dragging) return;
    dragging = false;
    panels.dragging = false;
    syncToDrawn();
    (e.currentTarget as HTMLElement).releasePointerCapture(e.pointerId);
  }

  function onKeyDown(e: KeyboardEvent) {
    const step = (e.shiftKey ? 24 : 8) * (edge === 'right' ? 1 : -1);
    const from = drawnWidth() ?? panels.widths[panel];
    if (e.key === 'ArrowLeft') {
      panels.set(panel, from - step);
      e.preventDefault();
    } else if (e.key === 'ArrowRight') {
      panels.set(panel, from + step);
      e.preventDefault();
    }
  }
</script>

<!-- A focusable resize separator is the ARIA "window splitter" pattern. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div
  bind:this={handle}
  class="resizer resizer--{edge} resizer--{placement}"
  class:dragging
  role="separator"
  aria-orientation="vertical"
  aria-label={label ?? `Resize ${panel} panel`}
  aria-valuenow={panels.widths[panel]}
  aria-valuemin={PANEL_CONFIG[panel].min}
  aria-valuemax={PANEL_CONFIG[panel].max}
  tabindex="0"
  onpointerdown={onPointerDown}
  onpointermove={onPointerMove}
  onpointerup={onPointerUp}
  onlostpointercapture={() => {
    dragging = false;
    panels.dragging = false;
  }}
  ondblclick={() => panels.reset(panel)}
  onkeydown={onKeyDown}
></div>

<style>
  .resizer {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 9px;
    z-index: 5;
    cursor: col-resize;
    background: transparent;
    touch-action: none;
  }
  /* Inside placement: anchored just inside the panel's edge. */
  .resizer--right {
    right: 0;
  }
  .resizer--left {
    left: 0;
  }

  /* The visible line: a quiet 2px rule on the panel's edge, stopping short of
     the rounded corners, shown only while hovered, dragged or focused
     (matching Rowmance's split dividers). */
  .resizer::after {
    content: '';
    position: absolute;
    top: var(--panel-radius);
    bottom: var(--panel-radius);
    width: 2px;
    border-radius: var(--radius-xs);
    background: var(--color-accent);
    opacity: 0;
    transition: opacity var(--transition-fast);
  }
  .resizer--right::after {
    right: 1px;
  }
  .resizer--left::after {
    left: 1px;
  }
  /* Border placement: the handle straddles the panel's 1px border (centred
     at −0.5px), so the line sits on the panel's edge with the grab area
     spilling into the gap — matching Rowmance's sidebar handles. */
  .resizer--border {
    width: 10px;
  }
  .resizer--border.resizer--right {
    right: -5.5px;
  }
  .resizer--border.resizer--left {
    left: -5.5px;
  }
  .resizer--border::after {
    left: 50%;
    right: auto;
    transform: translateX(-50%);
  }

  .resizer:hover::after,
  .resizer.dragging::after {
    opacity: 0.5;
  }
  .resizer:focus-visible {
    outline: none;
  }
  .resizer:focus-visible::after {
    opacity: 0.8;
  }
</style>

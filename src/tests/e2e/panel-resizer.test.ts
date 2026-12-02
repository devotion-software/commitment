/**
 * PanelResizer: drags start from the panel's drawn width, not the stored one,
 * so a panel that CSS has capped (after the window shrank) responds at once.
 */
import { describe, it, expect, beforeEach, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';
import { tick } from 'svelte';
import PanelResizer from '$lib/components/ui/PanelResizer.svelte';
import { usePanels, __resetPanelsStore } from '$lib/stores/panels.svelte';

// jsdom has no PointerEvent; a MouseEvent carries the clientX the drag reads.
if (typeof window.PointerEvent === 'undefined') {
  class PointerEvent extends MouseEvent {
    pointerId: number;
    constructor(type: string, init: PointerEventInit = {}) {
      super(type, init);
      this.pointerId = init.pointerId ?? 0;
    }
  }
  (window as unknown as { PointerEvent: typeof PointerEvent }).PointerEvent = PointerEvent;
}

describe('PanelResizer', () => {
  beforeEach(() => {
    localStorage.clear();
    __resetPanelsStore();
    HTMLElement.prototype.setPointerCapture ??= vi.fn();
    HTMLElement.prototype.releasePointerCapture ??= vi.fn();
  });

  function setup(cap: number) {
    const panels = usePanels();
    panels.set('diff', 620);
    render(PanelResizer, { props: { panel: 'diff', edge: 'left', label: 'Resize diff panel' } });
    const handle = screen.getByRole('separator', { name: 'Resize diff panel' });
    // The panel the handle sits in: drawn at the stored width, but CSS caps
    // it at `cap` (as max-width does after the window shrinks).
    vi.spyOn(handle.parentElement!, 'getBoundingClientRect').mockImplementation(
      () => ({ width: Math.min(panels.widths.diff, cap) }) as DOMRect,
    );
    return { panels, handle };
  }

  it('a drag starts from the drawn width when CSS has capped the panel', async () => {
    const { panels, handle } = setup(400);
    await fireEvent.pointerDown(handle, { clientX: 1000, pointerId: 1 });
    // Shrinking by 10px: from the drawn 400, not the stored 620 (which would
    // give 610 and leave the panel sitting at 400).
    await fireEvent.pointerMove(handle, { clientX: 1010, pointerId: 1 });
    expect(panels.widths.diff).toBe(390);
  });

  it('dragging past the cap goes no further, so reversing responds at once', async () => {
    const { panels, handle } = setup(400);
    await fireEvent.pointerDown(handle, { clientX: 1000, pointerId: 1 });
    // Asks for 600, but the panel stays drawn at 400.
    await fireEvent.pointerMove(handle, { clientX: 800, pointerId: 1 });
    await tick();
    await tick();
    expect(panels.widths.diff).toBe(400);
    await fireEvent.pointerMove(handle, { clientX: 1050, pointerId: 1 });
    expect(panels.widths.diff).toBe(360); // 400 − 50, clamped to the minimum
  });

  it('arrow keys nudge from the drawn width', async () => {
    const { panels, handle } = setup(400);
    await fireEvent.keyDown(handle, { key: 'ArrowLeft' });
    expect(panels.widths.diff).toBe(408);
  });
});

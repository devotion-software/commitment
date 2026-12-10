/** Gap kept between a dropdown and the window's edges. */
export const EDGE = 8;
/** Gap between the dropdown and the control it opens from. */
const GAP = 4;

export interface DropdownPlace {
  top: number;
  left: number;
  openUp: boolean;
  /** Tallest it may be and still fit on screen (it scrolls past that). */
  maxHeight: number;
  /** Widest it may be and still fit on screen. */
  maxWidth: number;
}

/**
 * Where to put a dropdown (position: fixed) opened from `anchor` so that it
 * never runs off the window in any direction: below the control, or above it
 * when there's more room there; nudged left from the control's left edge when
 * it would overflow the right side; and capped in height / width to the room
 * there is. `preferUp` (a menu opening from a footer) opens above while it
 * fits there, or when there's more room above than below.
 */
export function placeDropdown(
  anchor: Pick<DOMRect, 'top' | 'bottom' | 'left' | 'width'>,
  content: { width: number; height: number },
  view: { width: number; height: number } = {
    width: window.innerWidth,
    height: window.innerHeight,
  },
  maxH = 260,
  preferUp = false,
): DropdownPlace {
  const wanted = Math.min(content.height, maxH);
  const below = view.height - anchor.bottom - GAP - EDGE;
  const above = anchor.top - GAP - EDGE;
  const openUp = preferUp ? above >= wanted || above > below : below < wanted && above > below;
  const maxHeight = Math.max(0, Math.min(maxH, openUp ? above : below));
  const height = Math.min(wanted, maxHeight);
  const top = openUp ? anchor.top - GAP - height : anchor.bottom + GAP;

  const maxWidth = Math.max(0, view.width - 2 * EDGE);
  const width = Math.min(Math.max(content.width, anchor.width), maxWidth);
  const left = Math.max(EDGE, Math.min(anchor.left, view.width - EDGE - width));
  return { top, left, openUp, maxHeight, maxWidth };
}

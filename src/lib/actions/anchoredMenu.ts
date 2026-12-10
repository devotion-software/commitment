import { placeDropdown } from '$lib/util/dropdownPlace';

export interface AnchoredMenuOptions {
  /** The control it opens from. */
  anchor: HTMLElement | undefined;
  /** Open above the control while it fits (menus in a footer). */
  preferUp?: boolean;
  /** Tallest it grows before scrolling. */
  maxHeight?: number;
}

/**
 * A menu or popover that stays inside the window: moved to <body> (so no
 * clipping or transformed ancestor can misplace it), fixed next to its
 * control, above or below it whichever fits, nudged in from the sides, and
 * capped in height (scrolling inside) when the window is short. It follows
 * the control when the window resizes or scrolls, and its own size when its
 * contents change.
 */
export function anchoredMenu(node: HTMLElement, options: AnchoredMenuOptions) {
  let opts = options;
  document.body.appendChild(node);
  node.style.position = 'fixed';
  node.style.bottom = 'auto';
  node.style.right = 'auto';

  function place() {
    const anchor = opts.anchor;
    if (!anchor || !node.isConnected) return;
    node.style.maxHeight = '';
    const p = placeDropdown(
      anchor.getBoundingClientRect(),
      { width: node.offsetWidth, height: node.scrollHeight },
      { width: window.innerWidth, height: window.innerHeight },
      opts.maxHeight ?? 560,
      opts.preferUp ?? false,
    );
    node.style.top = `${p.top}px`;
    node.style.left = `${p.left}px`;
    node.style.maxWidth = `${p.maxWidth}px`;
    node.style.maxHeight = `${p.maxHeight}px`;
    node.style.overflowY = node.scrollHeight > p.maxHeight ? 'auto' : '';
    node.style.transformOrigin = p.openUp ? 'bottom left' : 'top left';
  }

  place();
  const frame = requestAnimationFrame(place);
  window.addEventListener('resize', place);
  window.addEventListener('scroll', place, true);
  const ro = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(place);
  ro?.observe(node);

  return {
    update(next: AnchoredMenuOptions) {
      opts = next;
      place();
    },
    destroy() {
      cancelAnimationFrame(frame);
      window.removeEventListener('resize', place);
      window.removeEventListener('scroll', place, true);
      ro?.disconnect();
      node.remove();
    },
  };
}

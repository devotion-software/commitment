//! Keyboard navigation for vertical lists (GitFox-style arrow-key movement).
//!
//! Rows expose a `data-nav-index` attribute and roving `tabindex` so exactly one
//! row is a tab stop; arrow keys move the selection (and DOM focus) between rows.
//! The logic is framework-free and kept tiny so each list view stays thin.

export interface ListNavOptions {
  /** Total number of rows in the list. */
  count: number;
  /** Index of the currently-selected row, or -1 when nothing is selected. */
  index: number;
  /** Select the row at `index` (loads its diff / detail, etc.). */
  select: (_index: number) => void;
  /** Optional: Space on the current row (e.g. toggle staging). */
  toggle?: (_index: number) => void;
  /** Optional: Enter on the current row (e.g. checkout / open). */
  activate?: (_index: number) => void;
}

/**
 * Handle an arrow-key list keydown. Moves the selection with ArrowUp/ArrowDown
 * (Home/End jump to the ends) and, when provided, runs `toggle` on Space and
 * `activate` on Enter. Returns true when the event was handled (already
 * `preventDefault`ed), so callers can stop there.
 */
export function handleListKeydown(e: KeyboardEvent, opts: ListNavOptions): boolean {
  const { count, index } = opts;
  if (count === 0) return false;

  switch (e.key) {
    case ' ':
    case 'Spacebar':
      if (opts.toggle && index >= 0) {
        e.preventDefault();
        opts.toggle(index);
        return true;
      }
      return false;
    case 'Enter':
      if (opts.activate && index >= 0) {
        e.preventDefault();
        opts.activate(index);
        return true;
      }
      return false;
  }

  let next = index;
  switch (e.key) {
    case 'ArrowDown':
      next = index < 0 ? 0 : Math.min(count - 1, index + 1);
      break;
    case 'ArrowUp':
      next = index < 0 ? 0 : Math.max(0, index - 1);
      break;
    case 'Home':
      next = 0;
      break;
    case 'End':
      next = count - 1;
      break;
    default:
      return false;
  }

  e.preventDefault();
  // Always (re)select when nothing was selected yet, otherwise only on a move.
  if (next !== index || index < 0) opts.select(next);
  return true;
}

/** Programmatically focus the row at `index` within `container` (roving focus). */
export function focusListItem(container: HTMLElement | null | undefined, index: number): void {
  const el = container?.querySelector<HTMLElement>(`[data-nav-index="${index}"]`);
  el?.focus();
}

/** True when `el` is a text-entry field, so list auto-focus should stand aside. */
export function isTextEntry(el: Element | null): boolean {
  if (!el) return false;
  const tag = el.tagName;
  return tag === 'INPUT' || tag === 'TEXTAREA' || (el as HTMLElement).isContentEditable === true;
}

// ── Horizontal panel navigation ───────────────────────────────────────────────
// Panels marked `data-focus-region` are traversed left/right with the arrow keys.
// Entering a region focuses its roving list item, or a `data-focus-target`
// fallback (e.g. the diff viewer) when the region has no list.

/** Focus a region's entry element. Returns true if something was focused. */
export function focusRegionEntry(region: Element): boolean {
  // A hidden (inert) panel — e.g. the projects rail or a collapsed side panel —
  // can't take focus; skip it.
  if (region.closest('[inert]')) return false;
  const el =
    region.querySelector<HTMLElement>('[data-nav-index][tabindex="0"]') ??
    region.querySelector<HTMLElement>('[data-nav-index]') ??
    region.querySelector<HTMLElement>('[data-focus-target]');
  if (el) {
    el.focus();
    return true;
  }
  return false;
}

/**
 * Move focus to the nearest `data-focus-region` in direction `dir` (+1 right,
 * -1 left) from the region currently containing `active`. Skips regions that
 * have no focusable entry. Returns true if focus moved.
 */
export function moveRegionFocus(
  container: HTMLElement,
  active: Element | null,
  dir: 1 | -1,
): boolean {
  if (!active) return false;
  const regions = Array.from(container.querySelectorAll<HTMLElement>('[data-focus-region]'));
  const idx = regions.findIndex((r) => r.contains(active));
  if (idx === -1) return false;
  for (let i = idx + dir; i >= 0 && i < regions.length; i += dir) {
    if (focusRegionEntry(regions[i])) return true;
  }
  return false;
}

/**
 * Like `moveRegionFocus`, but wraps around at the ends — Tab / ⇧Tab cycle
 * through the panels. Returns true if focus moved.
 */
export function cycleRegionFocus(
  container: HTMLElement,
  active: Element | null,
  dir: 1 | -1,
): boolean {
  const regions = Array.from(container.querySelectorAll<HTMLElement>('[data-focus-region]'));
  if (regions.length === 0) return false;
  const idx = active ? regions.findIndex((r) => r.contains(active)) : -1;
  for (let step = 1; step <= regions.length; step += 1) {
    const i = (((idx + dir * step) % regions.length) + regions.length) % regions.length;
    if (i === idx) break;
    if (focusRegionEntry(regions[i])) return true;
  }
  return false;
}

/**
 * Whether a view that just appeared may take focus for itself: not while the
 * user is typing, and not while they're browsing the projects rail (arrowing
 * through projects opens each one — its view mustn't pull focus away).
 */
export function mayGrabFocus(): boolean {
  const active = document.activeElement;
  if (isTextEntry(active)) return false;
  return !active?.closest('[data-focus-region="rail"]');
}

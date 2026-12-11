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
  // ⌘ / Ctrl / ⌥ with a key belongs to a shortcut (⌘⇧↓ fetches, say): the
  // list mustn't also move.
  if (e.metaKey || e.ctrlKey || e.altKey) return false;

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

/** Inputs that take no typing: their keys (Space toggles, arrows step) aren't text. */
const NON_TEXT_INPUTS = new Set([
  'checkbox',
  'radio',
  'button',
  'submit',
  'reset',
  'image',
  'file',
  'range',
  'color',
]);

/** True when `el` takes typed keys: a text field, a text area, a select
 *  (letters pick an option) or editable content. So list auto-focus and
 *  single-letter keys should stand aside. A checkbox or radio is not. */
export function isTextEntry(el: Element | null): boolean {
  if (!el) return false;
  const tag = el.tagName;
  if (tag === 'INPUT') return !NON_TEXT_INPUTS.has((el as HTMLInputElement).type);
  return tag === 'TEXTAREA' || tag === 'SELECT' || (el as HTMLElement).isContentEditable === true;
}

// ── Horizontal panel navigation ───────────────────────────────────────────────
// Panels marked `data-focus-region` are traversed left/right with the arrow keys.
// Entering a region focuses its roving list item, or a `data-focus-target`
// fallback (e.g. the diff viewer) when the region has no list.

/** Focus a region's entry element. Returns true if something was focused. */
export function focusRegionEntry(region: Element): boolean {
  // A hidden (inert) panel — e.g. a collapsed column —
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
 * Whether a view that just appeared may take keyboard focus: not while the
 * user is typing, nor while they're arrowing through the views sidebar (each
 * step there opens a view; the keyboard stays in the sidebar).
 */
export function mayGrabFocus(): boolean {
  const active = document.activeElement;
  return !isTextEntry(active) && !active?.closest('[data-focus-region="views"]');
}

// ── Page keys from the views sidebar ─────────────────────────────────────────
// The views' own keys (History's [ ] and ⇧⏎, Changes' Space / u / ⌫,
// Branches' F2 …) listen on their lists. With the keyboard in the views
// sidebar they'd never arrive, so the sidebar hands every key it doesn't use
// itself to the current view's list, the same as if that list had focus.

/** Keys the views sidebar keeps: moving through it and opening a view. */
const SIDEBAR_KEYS = new Set([
  'ArrowUp',
  'ArrowDown',
  'ArrowLeft',
  'ArrowRight',
  'Home',
  'End',
  'Enter',
  'Tab',
]);

/** Copies already handed to a view: the window's handler skips them. */
const forwardedKeys = new WeakSet<Event>();

/** A copy made by `forwardSidebarKey` (the original already went through the
 *  window's handler). */
export function isForwardedKey(e: Event): boolean {
  return forwardedKeys.has(e);
}

/**
 * With focus in the views sidebar (`data-focus-region="views"`), hand `e` to
 * the current view's main list inside `workspace` — its selected row, else its
 * first row or focus target. Returns true (and cancels `e`, so Space doesn't
 * also click the sidebar button) when the view handled it.
 */
export function forwardSidebarKey(e: KeyboardEvent, workspace: HTMLElement): boolean {
  if (SIDEBAR_KEYS.has(e.key)) return false;
  const active = document.activeElement;
  if (!active?.closest('[data-focus-region="views"]')) return false;
  // The view's main panel: its first focus region outside the sidebar.
  const region = Array.from(workspace.querySelectorAll<HTMLElement>('[data-focus-region]')).find(
    (r) => r.dataset.focusRegion !== 'views' && !r.closest('[inert]'),
  );
  const target =
    region?.querySelector<HTMLElement>('[data-nav-index][tabindex="0"]') ??
    region?.querySelector<HTMLElement>('[data-nav-index]') ??
    region?.querySelector<HTMLElement>('[data-focus-target]');
  if (!target) return false;
  const copy = new KeyboardEvent('keydown', {
    key: e.key,
    code: e.code,
    metaKey: e.metaKey,
    ctrlKey: e.ctrlKey,
    altKey: e.altKey,
    shiftKey: e.shiftKey,
    repeat: e.repeat,
    bubbles: true,
    cancelable: true,
  });
  forwardedKeys.add(copy);
  target.dispatchEvent(copy);
  if (!copy.defaultPrevented) return false;
  e.preventDefault();
  return true;
}

/**
 * radioGroups — native-radio keyboard behaviour for every custom
 * `role="radiogroup"` inside the node (theme tiles, accents, fonts, segmented
 * controls): the group is one Tab stop (its checked radio, else its first),
 * and ←/→/↑/↓ move to the previous / next radio and choose it, Home / End the
 * first / last. In a group that wraps onto several rows (theme tiles), ↑/↓
 * move to the nearest radio in the row above / below instead. ← / ↑ on the
 * first radio (or ↑ in the top row) is left unhandled, for the page.
 * Groups added later (a section switch) are picked up too.
 */

const RADIO = '[role="radio"]:not([disabled])';

function radiosOf(group: Element): HTMLElement[] {
  return Array.from(group.querySelectorAll<HTMLElement>(RADIO)).filter(
    (r) => r.closest('[role="radiogroup"]') === group,
  );
}

/** One Tab stop per group: the checked radio, else the first. */
function syncTabStops(root: HTMLElement) {
  // The node itself may be the group (a view's chips), or hold several.
  const groups = [
    ...(root.matches('[role="radiogroup"]') ? [root] : []),
    ...root.querySelectorAll('[role="radiogroup"]'),
  ];
  for (const group of groups) {
    const radios = radiosOf(group);
    const stop = radios.find((r) => r.getAttribute('aria-checked') === 'true') ?? radios[0];
    for (const r of radios) {
      const want = r === stop ? '0' : '-1';
      if (r.getAttribute('tabindex') !== want) r.setAttribute('tabindex', want);
    }
  }
}

/** The radios laid out in rows, top to bottom (one row when they don't wrap,
 *  or nothing has a layout). */
function rowsOf(radios: HTMLElement[]): HTMLElement[][] {
  const rows = new Map<number, HTMLElement[]>();
  for (const r of radios) {
    const top = Math.round(r.getBoundingClientRect().top);
    const key = [...rows.keys()].find((k) => Math.abs(k - top) < 4) ?? top;
    rows.set(key, [...(rows.get(key) ?? []), r]);
  }
  return [...rows.entries()].sort((a, b) => a[0] - b[0]).map(([, row]) => row);
}

/** ↑/↓ in a wrapped group: the radio in the next row nearest across. `null`
 *  past the top row (left to the page); the same radio past the bottom. */
function verticalTarget(radios: HTMLElement[], radio: HTMLElement, down: boolean) {
  const rows = rowsOf(radios);
  if (rows.length < 2) return undefined;
  const at = rows.findIndex((row) => row.includes(radio));
  const to = rows[at + (down ? 1 : -1)];
  if (!to) return down ? radio : null;
  const centre = (el: HTMLElement) => {
    const r = el.getBoundingClientRect();
    return r.left + r.width / 2;
  };
  const x = centre(radio);
  return to.reduce((best, r) => (Math.abs(centre(r) - x) < Math.abs(centre(best) - x) ? r : best));
}

export function radioGroups(node: HTMLElement) {
  function onKeydown(e: KeyboardEvent) {
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    const radio = (e.target as Element | null)?.closest<HTMLElement>(RADIO);
    const group = radio?.closest('[role="radiogroup"]');
    if (!radio || !group || !node.contains(group)) return;
    const radios = radiosOf(group);
    const at = radios.indexOf(radio);
    let next = -1;
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      const to = verticalTarget(radios, radio, e.key === 'ArrowDown');
      if (to === null) return;
      if (to) {
        e.preventDefault();
        e.stopPropagation();
        if (to !== radio) {
          to.focus();
          to.click();
        }
        return;
      }
    }
    // No wrapping: ← / ↑ off the first one is left to the page (Settings
    // goes back to its section list).
    if (e.key === 'ArrowRight' || e.key === 'ArrowDown') next = Math.min(radios.length - 1, at + 1);
    else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp') {
      if (at === 0) return;
      next = at - 1;
    } else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = radios.length - 1;
    else return;
    e.preventDefault();
    e.stopPropagation();
    const to = radios[next];
    to.focus();
    to.click();
  }

  syncTabStops(node);
  const observer = new MutationObserver(() => syncTabStops(node));
  observer.observe(node, {
    subtree: true,
    childList: true,
    attributes: true,
    attributeFilter: ['aria-checked'],
  });
  node.addEventListener('keydown', onKeydown);

  return {
    destroy() {
      observer.disconnect();
      node.removeEventListener('keydown', onKeydown);
    },
  };
}

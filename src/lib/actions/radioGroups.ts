/**
 * radioGroups — native-radio keyboard behaviour for every custom
 * `role="radiogroup"` inside the node (theme tiles, accents, fonts, segmented
 * controls): the group is one Tab stop (its checked radio, else its first),
 * and ←/→/↑/↓ move to the previous / next radio and choose it, Home / End the
 * first / last. ← / ↑ on the first radio is left unhandled, for the page.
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
  for (const group of root.querySelectorAll('[role="radiogroup"]')) {
    const radios = radiosOf(group);
    const stop = radios.find((r) => r.getAttribute('aria-checked') === 'true') ?? radios[0];
    for (const r of radios) {
      const want = r === stop ? '0' : '-1';
      if (r.getAttribute('tabindex') !== want) r.setAttribute('tabindex', want);
    }
  }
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

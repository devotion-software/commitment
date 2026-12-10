/**
 * The app's own tooltip, in place of the browser's `title`: styled like the
 * rest of the app, it shows sooner and stays inside the window.
 *
 * One tooltip element is shared by everything. `use:tooltip={text}` puts it
 * under (or above, near the bottom edge) an element while the pointer rests
 * on it; `showTooltipAt` / `hideTooltip` drive it by hand, at the pointer —
 * for things that aren't an element of their own, such as a graph line.
 *
 * After one tooltip has shown, the next shows at once (as macOS does), until
 * the pointer has been off them for a moment.
 */

/** Wait before the first tooltip shows. */
const DELAY = 450;
/** How long after one hides the next still shows at once. */
const WARM = 600;
/** Gap from the element or the pointer, and from the window's edges. */
const GAP = 6;
const EDGE = 4;

let el: HTMLDivElement | null = null;
let timer: ReturnType<typeof setTimeout> | null = null;
let coolTimer: ReturnType<typeof setTimeout> | null = null;
let warm = false;

function tip(): HTMLDivElement {
  if (el && el.isConnected) return el;
  el = document.createElement('div');
  el.className = 'app-tooltip';
  el.setAttribute('role', 'tooltip');
  el.hidden = true;
  document.body.appendChild(el);
  return el;
}

function clearTimer() {
  if (timer) clearTimeout(timer);
  timer = null;
}

/** Place the tooltip by a box: centred under it, above if there's no room. */
function place(
  t: HTMLDivElement,
  box: { left: number; right: number; top: number; bottom: number },
) {
  const w = t.offsetWidth;
  const h = t.offsetHeight;
  const vw = window.innerWidth;
  const vh = window.innerHeight;
  let x = (box.left + box.right) / 2 - w / 2;
  x = Math.max(EDGE, Math.min(x, vw - w - EDGE));
  let y = box.bottom + GAP;
  if (y + h > vh - EDGE) y = Math.max(EDGE, box.top - GAP - h);
  t.style.left = `${Math.round(x)}px`;
  t.style.top = `${Math.round(y)}px`;
}

function show(
  text: string,
  box: () => { left: number; right: number; top: number; bottom: number },
) {
  const t = tip();
  if (coolTimer) clearTimeout(coolTimer);
  coolTimer = null;
  t.textContent = text;
  t.hidden = false;
  place(t, box());
  warm = true;
}

/** Hide the tooltip (and cancel one about to show). */
export function hideTooltip(): void {
  clearTimer();
  if (el && !el.hidden) {
    el.hidden = true;
    if (coolTimer) clearTimeout(coolTimer);
    coolTimer = setTimeout(() => (warm = false), WARM);
  }
}

/** Show `text` by the pointer at (x, y), after the usual delay unless a
 *  tooltip showed just now. Call again as the pointer moves: a showing
 *  tooltip follows it. */
export function showTooltipAt(text: string, x: number, y: number): void {
  const box = () => ({ left: x, right: x, top: y - GAP, bottom: y + 10 });
  if (el && !el.hidden) {
    show(text, box);
    return;
  }
  clearTimer();
  if (warm) show(text, box);
  else timer = setTimeout(() => show(text, box), DELAY);
}

/** `use:tooltip={text}`: the app's tooltip for this element. An empty text
 *  shows none. */
export function tooltip(node: HTMLElement | SVGElement, text: string | null | undefined) {
  let current = text ?? '';

  const enter = () => {
    if (!current) return;
    clearTimer();
    const box = () => node.getBoundingClientRect();
    if (warm) show(current, box);
    else timer = setTimeout(() => node.isConnected && show(current, box), DELAY);
  };
  const leave = () => hideTooltip();

  node.addEventListener('pointerenter', enter);
  node.addEventListener('pointerleave', leave);
  node.addEventListener('pointerdown', leave);
  node.addEventListener('focusout', leave);
  window.addEventListener('scroll', leave, true);

  return {
    update(next: string | null | undefined) {
      current = next ?? '';
      if (el && !el.hidden && node.matches(':hover')) {
        if (current) el.textContent = current;
        else hideTooltip();
      }
    },
    destroy() {
      node.removeEventListener('pointerenter', enter);
      node.removeEventListener('pointerleave', leave);
      node.removeEventListener('pointerdown', leave);
      node.removeEventListener('focusout', leave);
      window.removeEventListener('scroll', leave, true);
      if (node.matches(':hover')) hideTooltip();
    },
  };
}

//! Svelte transitions that follow the app's motion tokens (SPEC §10), so the
//! Reduce motion setting and the system preference turn them off too.

import type { TransitionConfig } from 'svelte/transition';

/** The current value of a duration token (`--duration-panel` …) in ms. */
export function tokenMs(name: string): number {
  if (typeof document === 'undefined') return 0;
  const raw = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  const n = parseFloat(raw);
  if (!Number.isFinite(n)) return 0;
  return raw.endsWith('ms') ? n : raw.endsWith('s') ? n * 1000 : n;
}

/** The app's one curve, cubic-bezier(.2,.8,.2,1), as an easing function. */
export function easeOut(t: number): number {
  // Solve the bezier's x(s) = t by Newton's method, then return y(s).
  const bez = (a: number, b: number, s: number) =>
    3 * a * s * (1 - s) ** 2 + 3 * b * s ** 2 * (1 - s) + s ** 3;
  const dBez = (a: number, b: number, s: number) =>
    3 * a * (1 - s) ** 2 + 6 * (b - a) * s * (1 - s) + 3 * (1 - b) * s ** 2;
  let s = t;
  for (let i = 0; i < 6; i += 1) {
    const d = dBez(0.2, 0.2, s);
    if (Math.abs(d) < 1e-6) break;
    s -= (bez(0.2, 0.2, s) - t) / d;
    s = Math.min(1, Math.max(0, s));
  }
  return bez(0.8, 1, s);
}

/**
 * A side panel opening or closing: its width grows from (or shrinks to)
 * nothing while it fades and slides in from its outer edge, so the panels
 * beside it make room smoothly instead of jumping.
 */
export function panelSlide(
  node: HTMLElement,
  { edge = 'right' }: { edge?: 'left' | 'right' } = {},
): TransitionConfig {
  const width = node.getBoundingClientRect().width;
  const shift = edge === 'right' ? 24 : -24;
  return {
    duration: tokenMs('--duration-panel'),
    easing: easeOut,
    css: (t) => `
      width: ${t * width}px;
      min-width: 0;
      max-width: none;
      flex-shrink: 0;
      overflow: hidden;
      opacity: ${t};
      transform: translateX(${(1 - t) * shift}px);
    `,
  };
}

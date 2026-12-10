import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { hideTooltip, showTooltipAt, tooltip } from './tooltip';

const tip = () => document.querySelector<HTMLElement>('.app-tooltip');
const shown = () => !!tip() && !tip()!.hidden;

describe('tooltip', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => {
    hideTooltip();
    vi.runAllTimers();
    vi.useRealTimers();
    document.body.innerHTML = '';
  });

  it('shows the text after a short rest on the element, not as a title', () => {
    const node = document.createElement('span');
    document.body.appendChild(node);
    const action = tooltip(node, '10/12/2026 09:41');
    node.dispatchEvent(new Event('pointerenter'));
    expect(shown()).toBe(false);
    vi.advanceTimersByTime(500);
    expect(shown()).toBe(true);
    expect(tip()!.textContent).toBe('10/12/2026 09:41');
    expect(tip()!.getAttribute('role')).toBe('tooltip');
    expect(node.hasAttribute('title')).toBe(false);
    node.dispatchEvent(new Event('pointerleave'));
    expect(shown()).toBe(false);
    action.destroy();
  });

  it('shows the next one at once while warm, and none for empty text', () => {
    const a = document.createElement('span');
    const b = document.createElement('span');
    document.body.append(a, b);
    tooltip(a, 'A');
    const actB = tooltip(b, '');
    a.dispatchEvent(new Event('pointerenter'));
    vi.advanceTimersByTime(500);
    a.dispatchEvent(new Event('pointerleave'));
    b.dispatchEvent(new Event('pointerenter'));
    expect(shown()).toBe(false);
    actB.update('B');
    b.dispatchEvent(new Event('pointerenter'));
    expect(shown()).toBe(true);
    expect(tip()!.textContent).toBe('B');
  });

  it('can be shown by the pointer and hidden by hand', () => {
    showTooltipAt('main', 40, 40);
    vi.advanceTimersByTime(500);
    expect(tip()!.textContent).toBe('main');
    hideTooltip();
    expect(shown()).toBe(false);
  });
});

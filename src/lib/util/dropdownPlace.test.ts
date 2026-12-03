import { describe, it, expect } from 'vitest';
import { placeDropdown, EDGE } from './dropdownPlace';

const view = { width: 800, height: 600 };
const anchor = (left: number, top: number, width = 80, height = 28) => ({
  left,
  top,
  width,
  bottom: top + height,
});

describe('placeDropdown', () => {
  it('opens below the control, lined up with its left edge, when there is room', () => {
    const p = placeDropdown(anchor(100, 100), { width: 150, height: 120 }, view);
    expect(p).toMatchObject({ top: 132, left: 100, openUp: false });
  });

  it('moves left rather than run off the right side', () => {
    const p = placeDropdown(anchor(740, 100, 50), { width: 150, height: 60 }, view);
    expect(p.left).toBe(800 - EDGE - 150);
  });

  it('opens upward near the bottom', () => {
    const p = placeDropdown(anchor(100, 540), { width: 150, height: 120 }, view);
    expect(p.openUp).toBe(true);
    expect(p.top).toBe(540 - 4 - 120);
  });

  it('caps its size to the room there is', () => {
    const p = placeDropdown(
      anchor(0, 200),
      { width: 2000, height: 1000 },
      { width: 300, height: 400 },
    );
    expect(p.left).toBe(EDGE);
    expect(p.maxWidth).toBe(300 - 2 * EDGE);
    expect(p.maxHeight).toBeLessThanOrEqual(260);
    expect(p.top + p.maxHeight).toBeLessThanOrEqual(400 - EDGE);
  });
});

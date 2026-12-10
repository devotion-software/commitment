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

describe('placeDropdown, preferring to open up (a footer menu)', () => {
  const view = { width: 800, height: 600 };
  const chip = { top: 500, bottom: 540, left: 20, width: 200 };

  it('opens above while it fits there', () => {
    const p = placeDropdown(chip, { width: 400, height: 200 }, view, 560, true);
    expect(p.openUp).toBe(true);
    expect(p.top).toBe(500 - 4 - 200);
  });

  it('never runs off the top: a tall menu is capped and scrolls', () => {
    const p = placeDropdown(chip, { width: 400, height: 900 }, view, 900, true);
    expect(p.openUp).toBe(true);
    expect(p.top).toBeGreaterThanOrEqual(8);
    expect(p.maxHeight).toBe(500 - 4 - 8);
  });

  it('opens below when the control is near the top', () => {
    const near = { top: 40, bottom: 80, left: 20, width: 200 };
    const p = placeDropdown(near, { width: 400, height: 200 }, view, 560, true);
    expect(p.openUp).toBe(false);
    expect(p.top).toBe(84);
  });
});

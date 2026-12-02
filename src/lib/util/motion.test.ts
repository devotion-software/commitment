import { describe, it, expect } from 'vitest';
import { easeOut, tokenMs } from './motion';

describe('motion', () => {
  it('easeOut runs from 0 to 1 and front-loads the movement', () => {
    expect(easeOut(0)).toBeCloseTo(0);
    expect(easeOut(1)).toBeCloseTo(1);
    expect(easeOut(0.5)).toBeGreaterThan(0.8);
  });

  it('reads duration tokens in ms, 0 when unset', () => {
    document.documentElement.style.setProperty('--duration-test', '260ms');
    expect(tokenMs('--duration-test')).toBe(260);
    document.documentElement.style.setProperty('--duration-test', '0.2s');
    expect(tokenMs('--duration-test')).toBe(200);
    expect(tokenMs('--duration-missing')).toBe(0);
  });
});

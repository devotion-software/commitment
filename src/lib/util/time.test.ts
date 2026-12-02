import { describe, it, expect } from 'vitest';
import { fullTime } from './time';

describe('fullTime', () => {
  it('is the exact local date and time as DD/MM/YYYY HH:mm', () => {
    const t = new Date(2026, 11, 2, 9, 5, 42).getTime() / 1000;
    expect(fullTime(t)).toBe('02/12/2026 09:05');
  });
});

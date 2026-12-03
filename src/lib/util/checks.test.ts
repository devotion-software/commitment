import { describe, it, expect } from 'vitest';
import { checksSummary } from './checks';

const check = (status: string) => ({
  name: status,
  status,
  url: null,
  summary: null,
  durationSecs: null,
});
const ci = (...statuses: string[]) => ({ state: 'x', checks: statuses.map(check) });

describe('checksSummary', () => {
  it('says All when every check passed or every check failed', () => {
    expect(checksSummary(ci('success', 'success'))?.text).toBe('✓ All checks passed');
    expect(checksSummary(ci('failure', 'failure'))?.text).toBe('✕ All checks failed');
  });

  it('counts when only some failed, or some are still running', () => {
    expect(checksSummary(ci('success', 'failure'))?.text).toBe('✕ 1 of 2 checks passed');
    expect(checksSummary(ci('success', 'pending'))?.text).toBe('◐ 1 of 2 done · 1 running');
  });

  it('a lone check is just "Check passed" / "Check failed"; skipped ones don\'t count', () => {
    expect(checksSummary(ci('success', 'skipped'))?.text).toBe('✓ Check passed');
    expect(checksSummary(ci('failure'))?.text).toBe('✕ Check failed');
    expect(checksSummary(ci('skipped'))).toBeNull();
  });
});

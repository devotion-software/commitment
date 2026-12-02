import { describe, it, expect } from 'vitest';
import { fuzzyFilter, fuzzyMatches, fuzzyScore } from './fuzzy';

describe('fuzzy', () => {
  it('matches letters in order with gaps, ignoring case', () => {
    expect(fuzzyMatches('feature/checkout', 'fchk')).toBe(true);
    expect(fuzzyMatches('feature/checkout', 'FCO')).toBe(true);
    expect(fuzzyMatches('feature/checkout', 'kcf')).toBe(false);
  });

  it('matches each space-separated word on its own, in any order', () => {
    expect(fuzzyMatches('src/lib/stores/repo.svelte.ts', 'repo stores')).toBe(true);
    expect(fuzzyMatches('src/lib/stores/repo.svelte.ts', 'repo nope')).toBe(false);
  });

  it('ranks substrings first, then word-start and running matches', () => {
    const items = ['fix/schema-check', 'feature/checkout', 'chore/fcheck'];
    expect(fuzzyFilter(items, 'check', (s) => s)).toEqual([
      'feature/checkout',
      'fix/schema-check',
      'chore/fcheck',
    ]);
    expect(fuzzyScore('feature/checkout', 'fc')!).toBeGreaterThan(fuzzyScore('fix-ac', 'fc') ?? 0);
  });

  it('an empty query keeps everything in order', () => {
    const items = ['b', 'a'];
    expect(fuzzyFilter(items, '  ', (s) => s)).toBe(items);
  });
});

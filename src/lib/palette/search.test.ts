import { describe, it, expect, vi } from 'vitest';
import { searchPalette, type PaletteItem } from './search';

function item(id: string, title: string, keywords: string[] = []): PaletteItem {
  return { id, title, group: 'Actions', keywords, run: vi.fn() };
}

const items = [
  item('a', 'Open Repository…', ['open', 'clone']),
  item('b', 'Cycle Theme', ['dark', 'light']),
  item('c', 'Checkout main', ['main', 'checkout']),
  item('d', 'Checkout feature/login', ['feature', 'login', 'checkout']),
];

describe('searchPalette', () => {
  it('returns all items (capped) for an empty query', () => {
    expect(searchPalette(items, '')).toHaveLength(4);
    expect(searchPalette(items, '   ')).toHaveLength(4);
    expect(searchPalette(items, '', 2)).toHaveLength(2);
  });

  it('matches on title', () => {
    const res = searchPalette(items, 'cycle');
    expect(res[0].id).toBe('b');
  });

  it('matches on keywords', () => {
    const res = searchPalette(items, 'login');
    expect(res[0].id).toBe('d');
  });

  it('fuzzy-matches partial terms', () => {
    const res = searchPalette(items, 'checkout');
    const ids = res.map((r) => r.id);
    expect(ids).toContain('c');
    expect(ids).toContain('d');
  });

  it('returns nothing for a non-matching query', () => {
    expect(searchPalette(items, 'zzzznope')).toHaveLength(0);
  });
});

import Fuse from 'fuse.js';

/** A single actionable entry in the command palette. */
export interface PaletteItem {
  id: string;
  title: string;
  subtitle?: string;
  group: string;
  /** Current keyboard shortcut as a raw chord (e.g. `Mod+k`), shown on the right. */
  shortcut?: string;
  /** Extra terms to match against (branch names, aliases…). */
  keywords?: string[];
  run: () => void | Promise<void>;
}

/**
 * Fuzzy-search palette items. An empty query returns items in their original
 * order (capped); otherwise results are ranked by Fuse relevance.
 */
export function searchPalette(items: PaletteItem[], query: string, limit = 50): PaletteItem[] {
  const q = query.trim();
  if (!q) return items.slice(0, limit);

  const fuse = new Fuse(items, {
    keys: [
      { name: 'title', weight: 0.6 },
      { name: 'subtitle', weight: 0.2 },
      { name: 'keywords', weight: 0.2 },
    ],
    threshold: 0.4,
    ignoreLocation: true,
  });
  return fuse
    .search(q)
    .slice(0, limit)
    .map((r) => r.item);
}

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

/** A palette search index: build it once per set of items, then search it
 *  per keystroke. */
export function paletteIndex(items: PaletteItem[]): Fuse<PaletteItem> {
  return new Fuse(items, {
    keys: [
      { name: 'title', weight: 0.6 },
      { name: 'subtitle', weight: 0.2 },
      { name: 'keywords', weight: 0.2 },
    ],
    threshold: 0.4,
    ignoreLocation: true,
  });
}

/**
 * Fuzzy-search palette items. An empty query returns items in their original
 * order (capped); otherwise results are ranked by Fuse relevance. Pass a
 * prebuilt `index` (from `paletteIndex`) to skip rebuilding it.
 */
export function searchPalette(
  items: PaletteItem[],
  query: string,
  limit = 50,
  index?: Fuse<PaletteItem>,
): PaletteItem[] {
  const q = query.trim();
  if (!q) return items.slice(0, limit);
  return (index ?? paletteIndex(items))
    .search(q)
    .slice(0, limit)
    .map((r) => r.item);
}

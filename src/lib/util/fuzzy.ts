//! Fuzzy matching for every search box in the app.
//!
//! A query matches when its characters appear in the text in order, with
//! gaps allowed ("fchk" finds "feature/checkout"). Spaces split the query
//! into words that each match on their own, in any order. Matches are ranked:
//! a plain substring beats a scattered match, and letters that run together
//! or start a word ("fc" → Feature/Checkout) score higher than ones dotted
//! through the middle. Case-insensitive.

/** Characters after which a new word starts. */
const SEPARATORS = new Set(['/', '\\', '-', '_', '.', ' ', ':', '@', '(', '[']);

function isWordStart(text: string, i: number): boolean {
  if (i === 0) return true;
  const prev = text[i - 1];
  if (SEPARATORS.has(prev)) return true;
  // camelCase: a capital after a lowercase letter.
  const c = text[i];
  return c !== c.toLowerCase() && prev === prev.toLowerCase() && prev !== prev.toUpperCase();
}

/** Score one query word against the text, or null when it doesn't match. */
function wordScore(text: string, lower: string, word: string): number | null {
  const at = lower.indexOf(word);
  if (at >= 0) {
    // A substring: best, more so at a word start and earlier on.
    return 1000 + word.length * 10 + (isWordStart(text, at) ? 200 : 0) - Math.min(at, 100);
  }
  // In order with gaps: walk the text, preferring to keep runs going.
  let score = 0;
  let ti = 0;
  let prev = -2;
  for (const ch of word) {
    let found = -1;
    // Prefer the next occurrence that starts a word, if one comes before
    // the next plain occurrence's following character runs out.
    for (let j = ti; j < lower.length; j++) {
      if (lower[j] !== ch) continue;
      if (found < 0) found = j;
      if (j === prev + 1 || isWordStart(text, j)) {
        found = j;
        break;
      }
    }
    if (found < 0) return null;
    score += 1;
    if (found === prev + 1) score += 8;
    if (isWordStart(text, found)) score += 10;
    score -= Math.min(found - ti, 10) * 0.5;
    prev = found;
    ti = found + 1;
  }
  return score;
}

/** How well `query` fuzzy-matches `text` (higher is better), or null. An
 *  empty query matches everything with score 0. */
export function fuzzyScore(text: string, query: string): number | null {
  const words = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return 0;
  const lower = text.toLowerCase();
  let total = 0;
  for (const w of words) {
    const s = wordScore(text, lower, w);
    if (s === null) return null;
    total += s;
  }
  return total;
}

/** Whether `query` fuzzy-matches `text`. */
export function fuzzyMatches(text: string, query: string): boolean {
  return fuzzyScore(text, query) !== null;
}

/** The items matching `query`, best first (ties keep their order). An empty
 *  query returns `items` as they are. */
export function fuzzyFilter<T>(items: T[], query: string, text: (item: T) => string): T[] {
  if (!query.trim()) return items;
  const scored: { item: T; score: number; i: number }[] = [];
  items.forEach((item, i) => {
    const score = fuzzyScore(text(item), query);
    if (score !== null) scored.push({ item, score, i });
  });
  scored.sort((a, b) => b.score - a.score || a.i - b.i);
  return scored.map((s) => s.item);
}

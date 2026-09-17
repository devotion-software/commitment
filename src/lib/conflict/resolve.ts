import type { ConflictFile, ConflictSection } from '$lib/types';

/** A user's choice for a single conflict section. */
export type Choice = 'ours' | 'theirs' | 'both-ot' | 'both-to' | 'base' | 'custom';

/** Per-conflict editor state: the chosen resolution and any custom text. */
export interface SectionResolution {
  choice: Choice;
  /** Lines used when choice === 'custom'. */
  custom: string[];
}

/** Return the resolved lines for one conflict section under a given choice. */
export function resolvedLines(section: ConflictSection, res: SectionResolution): string[] {
  switch (res.choice) {
    case 'ours':
      return section.ours;
    case 'theirs':
      return section.theirs;
    case 'both-ot':
      return [...section.ours, ...section.theirs];
    case 'both-to':
      return [...section.theirs, ...section.ours];
    case 'base':
      return section.base;
    case 'custom':
      return res.custom;
    default:
      return section.ours;
  }
}

/** Index of the Nth conflict section within the file's full section list. */
export function conflictIndices(file: ConflictFile): number[] {
  const out: number[] = [];
  file.sections.forEach((s, i) => {
    if (s.kind === 'conflict') out.push(i);
  });
  return out;
}

/**
 * Reconstruct the full resolved file text from the section list and a map of
 * per-conflict resolutions (keyed by section index). Conflicts without an entry
 * default to "ours". Joins with '\n' and restores the trailing newline.
 */
export function buildResolvedText(
  file: ConflictFile,
  resolutions: Map<number, SectionResolution>,
): string {
  const lines: string[] = [];
  file.sections.forEach((section, i) => {
    if (section.kind === 'clean') {
      lines.push(...section.lines);
    } else {
      const res = resolutions.get(i) ?? { choice: 'ours' as Choice, custom: [] };
      lines.push(...resolvedLines(section, res));
    }
  });
  let text = lines.join('\n');
  if (file.trailingNewline && (text.length > 0 || file.sections.length > 0)) {
    text += '\n';
  }
  return text;
}

/** True when every conflict section has an explicit resolution chosen. */
export function allResolved(
  file: ConflictFile,
  resolutions: Map<number, SectionResolution>,
): boolean {
  return conflictIndices(file).every((i) => resolutions.has(i));
}

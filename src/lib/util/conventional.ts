/**
 * Conventional Commits (conventionalcommits.org): a summary that starts
 * `type(scope)!: subject`. Parsed from, and written back into, the summary
 * line so the picker and the text never disagree.
 */

export const COMMIT_TYPES: { type: string; hint: string }[] = [
  { type: 'feat', hint: 'a new feature' },
  { type: 'fix', hint: 'a bug fix' },
  { type: 'docs', hint: 'documentation only' },
  { type: 'style', hint: 'formatting, no code change' },
  { type: 'refactor', hint: 'neither fixes nor adds' },
  { type: 'perf', hint: 'faster' },
  { type: 'test', hint: 'tests only' },
  { type: 'build', hint: 'build or dependencies' },
  { type: 'ci', hint: 'CI configuration' },
  { type: 'chore', hint: 'other upkeep' },
  { type: 'revert', hint: 'undoes a commit' },
];

export interface Conventional {
  type: string;
  scope: string;
  breaking: boolean;
  subject: string;
}

const HEADER = /^([a-z]+)(?:\(([^)]*)\))?(!)?: ?(.*)$/;

/** The summary's parts, or null when it doesn't start `type(scope): `. */
export function parseConventional(summary: string): Conventional | null {
  const m = HEADER.exec(summary);
  if (!m) return null;
  return { type: m[1], scope: m[2] ?? '', breaking: !!m[3], subject: m[4] };
}

/** The summary these parts make (no type: just the subject). */
export function formatConventional(c: Conventional): string {
  if (!c.type) return c.subject;
  const scope = c.scope.trim() ? `(${c.scope.trim()})` : '';
  return `${c.type}${scope}${c.breaking ? '!' : ''}: ${c.subject}`;
}

/** Change one part of the summary, keeping the rest. A summary with no
 *  header yet becomes the subject. */
export function withPart(summary: string, part: Partial<Conventional>): string {
  const now = parseConventional(summary) ?? {
    type: '',
    scope: '',
    breaking: false,
    subject: summary,
  };
  return formatConventional({ ...now, ...part });
}

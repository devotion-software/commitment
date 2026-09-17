import { describe, it, expect } from 'vitest';
import type { ConflictFile, ConflictSection } from '$lib/types';
import {
  buildResolvedText,
  resolvedLines,
  conflictIndices,
  allResolved,
  type SectionResolution,
} from './resolve';

function clean(...lines: string[]): ConflictSection {
  return { kind: 'clean', lines, ours: [], theirs: [], base: [] };
}
function conflict(ours: string[], theirs: string[], base: string[] = []): ConflictSection {
  return { kind: 'conflict', lines: [], ours, theirs, base };
}

const file: ConflictFile = {
  path: 'f.txt',
  trailingNewline: true,
  unparseable: false,
  sections: [clean('top'), conflict(['ours'], ['theirs'], ['base']), clean('bottom')],
};

const R = (choice: SectionResolution['choice'], custom: string[] = []): SectionResolution => ({
  choice,
  custom,
});

describe('resolvedLines', () => {
  const c = conflict(['a'], ['b'], ['x']);
  it('handles each choice', () => {
    expect(resolvedLines(c, R('ours'))).toEqual(['a']);
    expect(resolvedLines(c, R('theirs'))).toEqual(['b']);
    expect(resolvedLines(c, R('both-ot'))).toEqual(['a', 'b']);
    expect(resolvedLines(c, R('both-to'))).toEqual(['b', 'a']);
    expect(resolvedLines(c, R('base'))).toEqual(['x']);
    expect(resolvedLines(c, R('custom', ['z']))).toEqual(['z']);
  });
});

describe('conflictIndices', () => {
  it('finds conflict section positions', () => {
    expect(conflictIndices(file)).toEqual([1]);
  });
});

describe('buildResolvedText', () => {
  it('reconstructs with an explicit choice', () => {
    const res = new Map([[1, R('theirs')]]);
    expect(buildResolvedText(file, res)).toBe('top\ntheirs\nbottom\n');
  });

  it('defaults unresolved conflicts to ours', () => {
    expect(buildResolvedText(file, new Map())).toBe('top\nours\nbottom\n');
  });

  it('supports both sides', () => {
    const res = new Map([[1, R('both-ot')]]);
    expect(buildResolvedText(file, res)).toBe('top\nours\ntheirs\nbottom\n');
  });

  it('omits the trailing newline when the original lacked one', () => {
    const noNl: ConflictFile = { ...file, trailingNewline: false };
    const res = new Map([[1, R('ours')]]);
    expect(buildResolvedText(noNl, res)).toBe('top\nours\nbottom');
  });
});

describe('allResolved', () => {
  it('is false until every conflict has a choice', () => {
    expect(allResolved(file, new Map())).toBe(false);
    expect(allResolved(file, new Map([[1, R('ours')]]))).toBe(true);
  });

  it('is true for a file with no conflicts', () => {
    const clean2: ConflictFile = { ...file, sections: [clean('only')] };
    expect(allResolved(clean2, new Map())).toBe(true);
  });
});

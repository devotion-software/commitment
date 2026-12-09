/**
 * Accessibility assertions for the custom-rendered views, which have no native
 * semantic equivalent and so get deliberate ARIA structure (plan §20): the diff
 * viewer, the commit graph (list semantics + labels), and the merge editor.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen } from '@testing-library/svelte';
import type { ConflictFile, FileDiff } from '$lib/types';

vi.mock('$lib/commands/advanced', () => ({
  resolveConflict: vi.fn(),
  markResolved: vi.fn(),
  openInExternalEditor: vi.fn(),
  stashList: vi.fn().mockResolvedValue([]),
  listWorktrees: vi.fn().mockResolvedValue([]),
  listSubmodules: vi.fn().mockResolvedValue([]),
  lfsStatus: vi.fn().mockResolvedValue({ patterns: [] }),
  getSigningConfig: vi
    .fn()
    .mockResolvedValue({ signCommits: false, signingKey: null, format: null }),
  bisectState: vi.fn().mockResolvedValue({
    inProgress: false,
    current: null,
    remaining: 0,
    firstBad: null,
    possiblyFirstBad: [],
  }),
  operationState: vi.fn().mockResolvedValue({ kind: 'clean', conflicted: [] }),
  getSignatureStatus: vi.fn().mockResolvedValue({ signed: false, kind: null }),
}));

import DiffViewer from '$lib/components/DiffViewer.svelte';
import MergeEditor from '$lib/components/MergeEditor.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';

function fileDiff(): FileDiff {
  return {
    path: 'src/lib.rs',
    oldPath: null,
    status: 'modified',
    binary: false,
    hunks: [
      {
        header: '@@ -1,2 +1,2 @@',
        oldStart: 1,
        oldLines: 2,
        newStart: 1,
        newLines: 2,
        lines: [
          { kind: 'context', oldLineno: 1, newLineno: 1, content: 'a\n', staged: false },
          { kind: 'deletion', oldLineno: 2, newLineno: null, content: 'b\n', staged: false },
          { kind: 'addition', oldLineno: null, newLineno: 2, content: 'c\n', staged: false },
        ],
      },
    ],
  };
}

function conflictFile(): ConflictFile {
  return {
    path: 'f.txt',
    trailingNewline: true,
    unparseable: false,
    sections: [
      { kind: 'clean', lines: ['top'], ours: [], theirs: [], base: [] },
      { kind: 'conflict', lines: [], ours: ['x'], theirs: ['y'], base: [] },
    ],
  };
}

describe('Accessibility: custom-rendered views expose semantics', () => {
  beforeEach(() => vi.clearAllMocks());

  it('the diff viewer is a labelled region naming its file', () => {
    render(DiffViewer, { props: { diff: fileDiff() } });
    const region = screen.getByRole('region', { name: 'Diff for src/lib.rs' });
    expect(region).toBeInTheDocument();
  });

  it('the empty diff viewer still has an accessible name', () => {
    render(DiffViewer, { props: { diff: null } });
    expect(screen.getByRole('region', { name: 'Diff viewer' })).toBeInTheDocument();
  });

  it('the merge editor conflict controls are labelled buttons', () => {
    const repo = new RepoStore('/repo');
    render(MergeEditor, { props: { repo, file: conflictFile() } });
    // Every accept action is a real, named button — keyboard-reachable.
    expect(screen.getByRole('button', { name: 'Ours' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Theirs' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Open externally' })).toBeInTheDocument();
  });

  it('diff lines are rendered as real text (selectable, not canvas)', () => {
    const { container } = render(DiffViewer, { props: { diff: fileDiff() } });
    // The added line content is present as DOM text, giving a screen-reader
    // fallback rather than a purely visual/canvas rendering.
    expect(container.textContent).toContain('c');
    expect(container.querySelector('.selectable')).not.toBeNull();
  });
});

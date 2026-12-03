/**
 * End-to-end UI test for the conflict-resolution flow, driving the real
 * MergeEditor + ConflictView components with mocked IPC — the kind of stateful
 * flow most worth exercising through the actual UI (plan §18).
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';
import type { ConflictFile } from '$lib/types';

vi.mock('$lib/commands/advanced', () => ({
  resolveConflict: vi.fn().mockResolvedValue(undefined),
  markResolved: vi.fn().mockResolvedValue(undefined),
  openInExternalEditor: vi.fn().mockResolvedValue(undefined),
  continueOperation: vi.fn().mockResolvedValue('newoid'),
  abortOperation: vi.fn().mockResolvedValue(undefined),
  getConflict: vi.fn(),
  // Everything the repo store touches on construction/refresh:
  stashList: vi.fn().mockResolvedValue([]),
  listWorktrees: vi.fn().mockResolvedValue([]),
  listSubmodules: vi.fn().mockResolvedValue([]),
  lfsStatus: vi.fn().mockResolvedValue({ patterns: [] }),
  getSigningConfig: vi
    .fn()
    .mockResolvedValue({ signCommits: false, signingKey: null, format: null }),
  bisectState: vi
    .fn()
    .mockResolvedValue({ inProgress: false, current: null, remaining: 0, firstBad: null }),
  operationState: vi.fn().mockResolvedValue({ kind: 'clean', conflicted: [] }),
  getSignatureStatus: vi.fn().mockResolvedValue({ signed: false, kind: null }),
}));

import * as adv from '$lib/commands/advanced';
import MergeEditor from '$lib/components/MergeEditor.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';

const mocked = vi.mocked(adv);

function conflictFile(): ConflictFile {
  return {
    path: 'src/app.ts',
    trailingNewline: true,
    unparseable: false,
    sections: [
      { kind: 'clean', lines: ['import x;'], ours: [], theirs: [], base: [] },
      { kind: 'conflict', lines: [], ours: ['const v = 1;'], theirs: ['const v = 2;'], base: [] },
      { kind: 'clean', lines: ['export default v;'], ours: [], theirs: [], base: [] },
    ],
  };
}

describe('E2E: conflict resolution via the merge editor', () => {
  beforeEach(() => vi.clearAllMocks());

  it('resolves a conflict by accepting "theirs" and marking resolved', async () => {
    const repo = new RepoStore('/repo');
    render(MergeEditor, { props: { repo, file: conflictFile() } });

    // The "Mark resolved" button is disabled until every conflict has a choice.
    const markResolved = screen.getByRole('button', { name: 'Mark resolved' });
    expect(markResolved).toBeDisabled();

    // Accept "theirs" for the one conflict section.
    await fireEvent.click(screen.getByRole('button', { name: 'Theirs' }));
    expect(markResolved).not.toBeDisabled();

    // Save the resolution.
    await fireEvent.click(markResolved);

    // The reconstructed file keeps the clean sections and uses the "theirs" side.
    expect(mocked.resolveConflict).toHaveBeenCalledWith(
      '/repo',
      'src/app.ts',
      'import x;\nconst v = 2;\nexport default v;\n',
    );
  });

  it('offers the external-editor escape hatch', async () => {
    const repo = new RepoStore('/repo');
    render(MergeEditor, { props: { repo, file: conflictFile() } });

    await fireEvent.click(screen.getByRole('button', { name: 'Open externally' }));
    // Loads the Open files with setting first, then opens.
    await vi.waitFor(() =>
      expect(mocked.openInExternalEditor).toHaveBeenCalledWith('/repo', 'src/app.ts', null),
    );

    await fireEvent.click(screen.getByRole('button', { name: 'Use file on disk' }));
    expect(mocked.markResolved).toHaveBeenCalledWith('/repo', 'src/app.ts');
  });

  it('accepting "both" concatenates ours then theirs', async () => {
    const repo = new RepoStore('/repo');
    render(MergeEditor, { props: { repo, file: conflictFile() } });

    await fireEvent.click(screen.getByRole('button', { name: 'Both' }));
    await fireEvent.click(screen.getByRole('button', { name: 'Mark resolved' }));

    expect(mocked.resolveConflict).toHaveBeenCalledWith(
      '/repo',
      'src/app.ts',
      'import x;\nconst v = 1;\nconst v = 2;\nexport default v;\n',
    );
  });
});

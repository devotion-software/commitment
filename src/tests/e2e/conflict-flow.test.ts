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
  takeConflictSide: vi.fn().mockResolvedValue(undefined),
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

import * as adv from '$lib/commands/advanced';
import MergeEditor from '$lib/components/MergeEditor.svelte';
import ConflictView from '$lib/components/ConflictView.svelte';
import { useToast } from '$lib/stores/toast.svelte';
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

  describe('a rebase paused on a conflict', () => {
    const progress = {
      branch: 'feature/x',
      onto: 'origin/main',
      step: 1,
      steps: 2,
      commit: 'abc1234',
      summary: 'Update baselines',
    };
    function pausedRepo() {
      const repo = new RepoStore('/repo');
      // Every file resolved, but the rebase still waits for Continue.
      repo.operation = { kind: 'rebase', conflicted: [], rebase: progress };
      return repo;
    }

    it('shows where it stopped and stays until continued, even when all is resolved', async () => {
      const repo = pausedRepo();
      expect(repo.resolving).toBe(true);
      const cont = vi.spyOn(repo, 'continueOperation').mockImplementation(async () => {
        repo.operation = { kind: 'clean', conflicted: [], rebase: null };
      });
      render(ConflictView, { props: { repo } });
      expect(screen.getByText('Rebasing feature/x onto origin/main')).toBeInTheDocument();
      expect(screen.getByText(/Step 1 of 2/)).toHaveTextContent('Update baselines');
      await fireEvent.click(screen.getByRole('button', { name: 'Continue' }));
      expect(cont).toHaveBeenCalled();
      expect(useToast().toasts.at(-1)?.message).toBe('Rebased feature/x onto origin/main.');
      expect(repo.resolving).toBe(false);
    });

    it('says when it stops again on the next conflict', async () => {
      const repo = pausedRepo();
      vi.spyOn(repo, 'continueOperation').mockImplementation(async () => {
        repo.operation = {
          kind: 'rebase',
          conflicted: ['a.txt'],
          rebase: { ...progress, step: 2, commit: 'def5678', summary: 'Second' },
        };
      });
      render(ConflictView, { props: { repo } });
      await fireEvent.click(screen.getByRole('button', { name: 'Continue' }));
      expect(useToast().toasts.at(-1)?.message).toMatch(
        /paused again on def5678 “Second” \(step 2 of 2\)/,
      );
    });

    it('Abort puts the branch back', async () => {
      const repo = pausedRepo();
      const abort = vi.spyOn(repo, 'abortOperation').mockResolvedValue();
      render(ConflictView, { props: { repo } });
      await fireEvent.click(screen.getByRole('button', { name: 'Abort' }));
      expect(abort).toHaveBeenCalled();
      expect(useToast().toasts.at(-1)?.message).toBe('Rebase aborted: feature/x is as it was.');
    });

    it('names the sides after the branches, and keeps one whole version of a binary file', async () => {
      const repo = pausedRepo();
      repo.operation = { kind: 'rebase', conflicted: ['logo.png'], rebase: progress };
      const png: ConflictFile = {
        path: 'logo.png',
        sections: [],
        trailingNewline: false,
        unparseable: true,
        binary: true,
      };
      render(MergeEditor, { props: { repo, file: png } });
      expect(
        screen.getByText(/binary file, so it can't be merged line by line/),
      ).toBeInTheDocument();
      expect(screen.queryByText(/markers couldn't be parsed/)).toBeNull();
      expect(screen.queryByRole('button', { name: 'Mark resolved' })).toBeNull();
      await fireEvent.click(screen.getByRole('button', { name: "Keep feature/x's version" }));
      expect(mocked.takeConflictSide).toHaveBeenCalledWith('/repo', 'logo.png', 'theirs');
      await fireEvent.click(screen.getByRole('button', { name: "Keep origin/main's version" }));
      expect(mocked.takeConflictSide).toHaveBeenCalledWith('/repo', 'logo.png', 'ours');
    });

    it('labels each conflict with the branch names', async () => {
      const repo = pausedRepo();
      render(MergeEditor, { props: { repo, file: conflictFile() } });
      await fireEvent.click(screen.getByRole('button', { name: 'feature/x' }));
      await fireEvent.click(screen.getByRole('button', { name: 'Mark resolved' }));
      expect(mocked.resolveConflict).toHaveBeenCalledWith(
        '/repo',
        'src/app.ts',
        'import x;\nconst v = 2;\nexport default v;\n',
      );
    });
  });
});

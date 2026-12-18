import { describe, it, expect } from 'vitest';
import type { FileStatus, RepoStatus, StatusEntry } from '$lib/types';
import { newFilesToStage } from './autoStage';

function entry(path: string, status: FileStatus, staged: boolean): StatusEntry {
  return {
    path,
    origPath: null,
    status,
    staged,
    unstaged: !staged,
    additions: 1,
    deletions: 0,
  };
}

function status(staged: StatusEntry[], unstaged: StatusEntry[]): RepoStatus {
  return { branch: 'main', upstream: null, ahead: 0, behind: 0, detached: false, staged, unstaged };
}

describe('newFilesToStage', () => {
  it('leaves the files there on opening alone', () => {
    const r = newFilesToStage(null, status([], [entry('a', 'new', false)]), true);
    expect(r.stage).toEqual([]);
    expect([...r.known]).toEqual(['a']);
  });

  it('stages a file that appears while nothing is staged', () => {
    const known = new Set(['a']);
    const s = status([], [entry('a', 'new', false), entry('b', 'new', false)]);
    expect(newFilesToStage(known, s, true).stage).toEqual(['b']);
  });

  it('ignores modified files', () => {
    const s = status([], [entry('m', 'modified', false)]);
    expect(newFilesToStage(new Set(), s, true).stage).toEqual([]);
  });

  it('leaves a new file unstaged when something is already staged', () => {
    const s = status([entry('m', 'modified', true)], [entry('b', 'new', false)]);
    const r = newFilesToStage(new Set(), s, true);
    expect(r.stage).toEqual([]);
    // And doesn't stage it later, once the other file is committed.
    expect(newFilesToStage(r.known, status([], [entry('b', 'new', false)]), true).stage).toEqual(
      [],
    );
  });

  it('does not stage a file again after it was unstaged', () => {
    const first = newFilesToStage(new Set(), status([], [entry('b', 'new', false)]), true);
    expect(first.stage).toEqual(['b']);
    const staged = newFilesToStage(first.known, status([entry('b', 'new', true)], []), true);
    const unstaged = newFilesToStage(staged.known, status([], [entry('b', 'new', false)]), true);
    expect(unstaged.stage).toEqual([]);
  });

  it('stages nothing during a merge, rebase or other operation', () => {
    const s = status([], [entry('b', 'new', false)]);
    expect(newFilesToStage(new Set(), s, false).stage).toEqual([]);
  });
});

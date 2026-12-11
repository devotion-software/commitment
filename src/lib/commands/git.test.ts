import { describe, it, expect, vi, beforeEach } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import * as git from './git';

const mockInvoke = vi.mocked(invoke);

describe('git command wrappers', () => {
  beforeEach(() => {
    mockInvoke.mockReset();
    mockInvoke.mockResolvedValue(undefined);
  });

  it('getStatus passes the repo path', async () => {
    await git.getStatus('/repo');
    expect(mockInvoke).toHaveBeenCalledWith('get_status', { path: '/repo' });
  });

  it('stageFile passes path and file', async () => {
    await git.stageFile('/repo', 'a.txt');
    expect(mockInvoke).toHaveBeenCalledWith('stage_file', { path: '/repo', file: 'a.txt' });
  });

  it('getFileDiff passes the staged flag', async () => {
    await git.getFileDiff('/repo', 'a.txt', true);
    expect(mockInvoke).toHaveBeenCalledWith('get_file_diff', {
      path: '/repo',
      file: 'a.txt',
      staged: true,
    });
  });

  it('createCommit passes the message', async () => {
    await git.createCommit('/repo', 'hello');
    expect(mockInvoke).toHaveBeenCalledWith('create_commit', {
      path: '/repo',
      message: 'hello',
      authorName: null,
      authorEmail: null,
      verify: true,
    });
  });

  it('createBranch defaults startPoint to null', async () => {
    await git.createBranch('/repo', 'feature');
    expect(mockInvoke).toHaveBeenCalledWith('create_branch', {
      path: '/repo',
      name: 'feature',
      startPoint: null,
    });
  });

  it('renameBranch maps to old/new keys', async () => {
    await git.renameBranch('/repo', 'a', 'b');
    expect(mockInvoke).toHaveBeenCalledWith('rename_branch', {
      path: '/repo',
      old: 'a',
      new: 'b',
      force: false,
    });
  });

  it('stageHunk passes the hunk index', async () => {
    await git.stageHunk('/repo', 'a.txt', 2);
    expect(mockInvoke).toHaveBeenCalledWith('stage_hunk', {
      path: '/repo',
      file: 'a.txt',
      hunk: 2,
    });
  });

  it('stageLines passes hunk index and selected lines', async () => {
    await git.stageLines('/repo', 'a.txt', 0, [1, 4, 5]);
    expect(mockInvoke).toHaveBeenCalledWith('stage_lines', {
      path: '/repo',
      file: 'a.txt',
      hunk: 0,
      lines: [1, 4, 5],
    });
  });

  it('getCommitGraph passes a null limit by default', async () => {
    mockInvoke.mockResolvedValue({ commits: [], edges: [], columns: 1 });
    await git.getCommitGraph('/repo');
    expect(mockInvoke).toHaveBeenCalledWith('get_commit_graph', {
      path: '/repo',
      limit: null,
      scope: null,
    });
  });

  it('searchCommits passes the query', async () => {
    mockInvoke.mockResolvedValue([]);
    await git.searchCommits('/repo', 'login', 20);
    expect(mockInvoke).toHaveBeenCalledWith('search_commits', {
      path: '/repo',
      query: 'login',
      limit: 20,
    });
  });

  it('compareBranches passes base and compare, since the split by default', async () => {
    mockInvoke.mockResolvedValue({});
    await git.compareBranches('/repo', 'HEAD', 'feature');
    expect(mockInvoke).toHaveBeenCalledWith('compare_branches', {
      path: '/repo',
      base: 'HEAD',
      compare: 'feature',
      sinceSplit: true,
    });
    await git.compareFileDiff('/repo', 'main', 'feature', false, 'a.ts');
    expect(mockInvoke).toHaveBeenCalledWith('compare_file_diff', {
      path: '/repo',
      base: 'main',
      compare: 'feature',
      sinceSplit: false,
      file: 'a.ts',
    });
  });

  it('pull returns the backend outcome', async () => {
    mockInvoke.mockResolvedValue('fastForwarded');
    const outcome = await git.pull('/repo', 'origin');
    expect(outcome).toBe('fastForwarded');
    expect(mockInvoke).toHaveBeenCalledWith('pull', { path: '/repo', remote: 'origin' });
  });
});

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
    expect(mockInvoke).toHaveBeenCalledWith('create_commit', { path: '/repo', message: 'hello' });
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

  it('pull returns the backend outcome', async () => {
    mockInvoke.mockResolvedValue('fastForwarded');
    const outcome = await git.pull('/repo', 'origin');
    expect(outcome).toBe('fastForwarded');
    expect(mockInvoke).toHaveBeenCalledWith('pull', { path: '/repo', remote: 'origin' });
  });
});

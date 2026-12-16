import { describe, it, expect } from 'vitest';
import type { ProjectInfo } from '$lib/types';
import {
  canPullProject,
  canPushProject,
  compactNumber,
  projectPills,
  shortRemote,
  tildePath,
} from './projectFormat';

describe('compactNumber', () => {
  it('abbreviates thousands and millions', () => {
    expect(compactNumber(999)).toBe('999');
    expect(compactNumber(1000)).toBe('1k');
    expect(compactNumber(1234)).toBe('1.2k');
    expect(compactNumber(34_499)).toBe('34k');
    expect(compactNumber(1_500_000)).toBe('1.5M');
  });
});

describe('tildePath', () => {
  it('shortens home directories', () => {
    expect(tildePath('/Users/sam/Projects/x')).toBe('~/Projects/x');
    expect(tildePath('/home/sam')).toBe('~');
    expect(tildePath('/opt/x')).toBe('/opt/x');
  });
});

describe('shortRemote', () => {
  it('normalises ssh and https URLs', () => {
    expect(shortRemote('git@github.com:owner/repo.git')).toBe('github.com/owner/repo');
    expect(shortRemote('https://user:tok@gitlab.com/g/r.git')).toBe('gitlab.com/g/r');
    expect(shortRemote('ssh://git@host:22/a/b')).toBe('host:22/a/b');
    expect(shortRemote('/srv/repos/x.git')).toBe('/srv/repos/x');
  });

  describe('projectPills', () => {
    const base = {
      branch: 'main',
      detached: false,
      upstream: 'origin/main',
      upstreamGone: false,
      mergedInto: null,
      ahead: 0,
      behind: 0,
      staged: 0,
      modified: 0,
      untracked: 0,
      conflicted: 0,
      remotes: [{ name: 'origin', url: 'git@github.com:acme/x.git' }],
    } as unknown as ProjectInfo;
    const labels = (i: Partial<ProjectInfo>) => projectPills({ ...base, ...i }).map((p) => p.label);

    it('says when all is well', () => {
      expect(labels({})).toEqual(['Clean · up to date']);
    });

    it('says what there is to do, in plain words', () => {
      expect(labels({ modified: 2, untracked: 1, ahead: 1, behind: 3 })).toEqual([
        '3 uncommitted files',
        'Both sides changed',
        '↑ 1 to push',
        '↓ 3 to pull',
      ]);
      expect(labels({ upstream: null })).toEqual(['Branch not on GitHub yet']);
    });

    it('offers Push, Publish or Pull as fits', () => {
      expect(canPushProject({ ...base, ahead: 1 })).toBe(true);
      expect(canPushProject({ ...base, ahead: 1, behind: 1 })).toBe(false);
      expect(canPushProject({ ...base, upstream: null })).toBe(true);
      expect(canPullProject({ ...base, behind: 2 })).toBe(true);
      expect(canPullProject(base)).toBe(false);
    });
  });
});

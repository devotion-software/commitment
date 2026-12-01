import { describe, it, expect } from 'vitest';
import { compactNumber, shortRemote, tildePath } from './projectFormat';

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
});

import { describe, it, expect } from 'vitest';
import {
  forgeFromUrl,
  remoteLabel,
  fileParts,
  statusWord,
  plural,
  webUrl,
  newPullRequestUrl,
} from './wording';

describe('wording', () => {
  it('names the forge from ssh and https remote URLs', () => {
    expect(forgeFromUrl('git@github.com:acme/web.git')).toBe('GitHub');
    expect(forgeFromUrl('https://gitlab.example.net/g/r.git')).toBe('GitLab');
    expect(forgeFromUrl('https://user@bitbucket.org/t/r')).toBe('Bitbucket');
    expect(forgeFromUrl('ssh://git@code.example.com/r.git')).toBeNull();
  });

  it("labels the upstream's remote by forge, else by name", () => {
    const remotes = [
      { name: 'origin', url: 'git@github.com:acme/web.git' },
      { name: 'mirror', url: 'https://code.example.com/web.git' },
    ];
    expect(remoteLabel(remotes, 'origin/main')).toBe('GitHub');
    expect(remoteLabel(remotes, 'mirror/main')).toBe('mirror');
    expect(remoteLabel(remotes, null)).toBe('GitHub');
    expect(remoteLabel([], null)).toBe('the remote');
  });

  it('splits a path into name and directory', () => {
    expect(fileParts('src/ui/Button.tsx')).toEqual({ name: 'Button.tsx', dir: 'src/ui' });
    expect(fileParts('README.md')).toEqual({ name: 'README.md', dir: '' });
  });

  it('words a file status plainly', () => {
    expect(statusWord('modified')).toEqual({ label: 'Edited', tone: 'warning' });
    expect(statusWord('new')).toEqual({ label: 'New', tone: 'success' });
    expect(statusWord('deleted')).toEqual({ label: 'Deleted', tone: 'danger' });
  });

  it('pluralises', () => {
    expect(plural(1, 'file')).toBe('1 file');
    expect(plural(2, 'file')).toBe('2 files');
  });

  it('turns git remote URLs into web addresses', () => {
    expect(webUrl('git@github.com:acme/web.git')).toBe('https://github.com/acme/web');
    expect(webUrl('https://user@gitlab.example.net/g/r.git')).toBe(
      'https://gitlab.example.net/g/r',
    );
    expect(webUrl('ssh://git@bitbucket.org:22/t/r.git')).toBe('https://bitbucket.org/t/r');
  });

  it("builds each forge's new pull request page", () => {
    expect(newPullRequestUrl('git@github.com:acme/web.git', 'feature/x', 'main')).toBe(
      'https://github.com/acme/web/compare/main...feature%2Fx?expand=1',
    );
    expect(newPullRequestUrl('git@gitlab.com:g/r.git', 'f', 'main')).toContain(
      '/-/merge_requests/new?merge_request%5Bsource_branch%5D=f',
    );
    expect(newPullRequestUrl('https://code.example.com/r.git', 'f', 'main')).toBeNull();
  });
});

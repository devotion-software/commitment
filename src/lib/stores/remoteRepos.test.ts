import { describe, it, expect } from 'vitest';
import type { Account } from '$lib/types';
import type { RemoteRepo } from '$lib/commands/forge';
import { suggestRepo, type RemoteRepoItem } from './remoteRepos.svelte';

const account = (username: string) => ({ id: username, username }) as Account;

function item(owner: string, name: string, by = account('jo')): RemoteRepoItem {
  return {
    key: `${by.id}:${owner}/${name}`,
    repo: { owner, name, fullName: `${owner}/${name}` } as RemoteRepo,
    account: by,
  };
}

describe('suggestRepo', () => {
  it('matches the folder name loosely: case, dashes, dots, underscores and spaces aside', () => {
    const site = item('jo', 'my-site');
    expect(suggestRepo([item('jo', 'notes'), site], 'My_Site')).toBe(site);
    expect(suggestRepo([site], 'my.site')).toBe(site);
    expect(suggestRepo([site], 'My Site')).toBe(site);
  });

  it("prefers the account owner's own repository", () => {
    const theirs = item('acme', 'site');
    const mine = item('jo', 'site');
    expect(suggestRepo([theirs, mine], 'site')).toBe(mine);
    expect(suggestRepo([theirs], 'site')).toBe(theirs);
  });

  it('suggests nothing without a match', () => {
    expect(suggestRepo([item('jo', 'site')], 'sites')).toBeNull();
    expect(suggestRepo([item('jo', 'site')], '')).toBeNull();
    expect(suggestRepo([], 'site')).toBeNull();
  });
});

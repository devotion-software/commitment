/**
 * The pull request cache keeps the most recently opened few (each holds a
 * whole diff), and row checks only for pull requests still open.
 */
import { describe, it, expect, vi } from 'vitest';
import type { PullRequest } from '$lib/types';

vi.mock('$lib/commands/forge', async (orig) => ({
  ...(await orig<typeof import('$lib/commands/forge')>()),
  getPrComments: vi.fn().mockResolvedValue([]),
  getCiStatus: vi.fn().mockResolvedValue(null),
  getPrDiff: vi.fn().mockResolvedValue([]),
  getPrReviews: vi.fn().mockResolvedValue([]),
  getPrDetails: vi.fn().mockResolvedValue(null),
  listPullRequests: vi.fn(),
}));

import { RepoStore, PR_CACHE_MAX } from '$lib/stores/repo.svelte';
import * as forge from '$lib/commands/forge';

const pr = (number: number) =>
  ({ number, sourceBranch: `b${number}`, headSha: null }) as unknown as PullRequest;

describe('pull request cache', () => {
  it('keeps the most recently opened, and forgets the least recently used', async () => {
    const repo = new RepoStore('/repo');
    const diff = vi.mocked(forge.getPrDiff);
    await repo.prs.selectPr(pr(1));
    for (let n = 2; n <= PR_CACHE_MAX; n++) await repo.prs.selectPr(pr(n));
    // 1 is used again, so 2 is now the oldest.
    diff.mockClear();
    await repo.prs.selectPr(pr(1));
    expect(diff).not.toHaveBeenCalled();
    await repo.prs.selectPr(pr(PR_CACHE_MAX + 1));
    diff.mockClear();
    await repo.prs.selectPr(pr(1));
    expect(diff).not.toHaveBeenCalled();
    await repo.prs.selectPr(pr(2));
    expect(diff).toHaveBeenCalledWith('/repo', 2);
  });

  it('drops row checks of pull requests no longer open', async () => {
    const repo = new RepoStore('/repo');
    repo.hasForge = true;
    repo.prs.prRowInfo = { 1: { ci: null, details: null }, 2: { ci: null, details: null } };
    vi.mocked(forge.listPullRequests).mockResolvedValue([pr(2)]);
    await repo.prs.loadPullRequests();
    expect(Object.keys(repo.prs.prRowInfo)).toEqual(['2']);
  });
});

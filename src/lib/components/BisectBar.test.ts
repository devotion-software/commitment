import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';
import BisectBar from './BisectBar.svelte';
import type { RepoStore } from '$lib/stores/repo.svelte';
import type { BisectState } from '$lib/types';

const A = 'a'.repeat(40);
const B = 'b'.repeat(40);
const C = 'c'.repeat(40);

function setup(bisect: Partial<BisectState>) {
  const repo = {
    busy: false,
    bisect: {
      inProgress: false,
      current: null,
      remaining: 0,
      firstBad: null,
      possiblyFirstBad: [],
      ...bisect,
    },
    bisectMark: vi.fn(),
    bisectReset: vi.fn(),
  };
  render(BisectBar, { props: { repo: repo as unknown as RepoStore } });
  return repo;
}

describe('BisectBar', () => {
  it('shows nothing when no bisect is running', () => {
    setup({});
    expect(screen.queryByRole('status')).toBeNull();
  });

  it('marks the commit under test', async () => {
    const repo = setup({ inProgress: true, current: A, remaining: 5 });
    expect(screen.getByRole('status')).toHaveTextContent('aaaaaaaaaa');
    expect(screen.getByRole('status')).toHaveTextContent('~5 left');
    await fireEvent.click(screen.getByRole('button', { name: 'Good' }));
    await fireEvent.click(screen.getByRole('button', { name: 'Bad' }));
    await fireEvent.click(screen.getByRole('button', { name: 'Skip' }));
    expect(repo.bisectMark.mock.calls).toEqual([['good'], ['bad'], ['skip']]);
    await fireEvent.click(screen.getByRole('button', { name: 'Abort' }));
    expect(repo.bisectReset).toHaveBeenCalled();
  });

  it('names the first bad commit', () => {
    setup({ firstBad: A });
    const bar = screen.getByRole('status');
    expect(bar).toHaveTextContent('First bad commit: aaaaaaaaaa');
    expect(bar).not.toHaveTextContent('skipped');
  });

  it('says when a skipped commit could be the first bad one instead', () => {
    setup({ firstBad: A, possiblyFirstBad: [B] });
    expect(screen.getByRole('status')).toHaveTextContent('aaaaaaaaaa or the skipped bbbbbbbbbb');
  });

  it('lists several skipped commits that could be it', () => {
    setup({ firstBad: A, possiblyFirstBad: [B, C] });
    expect(screen.getByRole('status')).toHaveTextContent(
      'or one of the skipped bbbbbbbbbb, cccccccccc',
    );
  });
});

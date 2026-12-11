/**
 * Sync progress and Cancel: a fetch shows how far it's got in the sync
 * button, and Cancel stops it without reporting a failure.
 */
import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';

let finish!: (e?: unknown) => void;
vi.mock('$lib/commands/git', async (orig) => ({
  ...(await orig<typeof import('$lib/commands/git')>()),
  fetch: vi.fn(
    () =>
      new Promise<void>((resolve, reject) => {
        finish = (e) => (e ? reject(e) : resolve());
      }),
  ),
  cancelTransfer: vi.fn(async () => finish({ code: 'CANCELLED', message: 'Stopped.' })),
}));

import SyncButton from '$lib/components/header/SyncButton.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';
import * as git from '$lib/commands/git';

describe('Sync progress', () => {
  it('shows the fetch’s progress and Cancel stops it quietly', async () => {
    const { listen } = await import('@tauri-apps/api/event');
    let report!: (e: { payload: git.TransferProgress }) => void;
    vi.mocked(listen).mockImplementationOnce(async (_name, handler) => {
      report = handler as typeof report;
      return () => {};
    });
    const repo = new RepoStore('/repo');
    repo.remotes = [{ name: 'origin', url: 'x' }];
    vi.spyOn(repo, 'refresh').mockResolvedValue();
    const fail = vi.spyOn(repo, 'fail');
    render(SyncButton, { props: { repo } });

    const done = repo.fetch('origin').catch(() => {});
    await waitFor(() => expect(report).toBeTypeOf('function'));
    report({
      payload: {
        path: '/repo',
        op: 'fetch',
        phase: 'receiving',
        done: 30,
        total: 120,
        bytes: 2048,
      },
    });
    // Another repository's transfer isn't this one's.
    report({
      payload: { path: '/other', op: 'fetch', phase: 'receiving', done: 1, total: 2, bytes: 1 },
    });
    await waitFor(() => expect(screen.getByText('Fetching… 25%')).toBeInTheDocument());

    await fireEvent.click(screen.getByRole('button', { name: 'Cancel fetch' }));
    expect(git.cancelTransfer).toHaveBeenCalledWith('/repo');
    await done;
    expect(fail).not.toHaveBeenCalled();
    expect(repo.transfer).toBeNull();
    expect(screen.queryByRole('button', { name: 'Cancel fetch' })).toBeNull();
  });
});

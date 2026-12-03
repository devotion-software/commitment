/**
 * The Checks view: CI runs for this branch or all, a run's jobs and steps in
 * the details panel, a job's log with its errors marked, and re-running.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, waitFor, within, fireEvent } from '@testing-library/svelte';
import type { CiRun } from '$lib/types';

function run(over: Partial<CiRun> & { id: string }): CiRun {
  return {
    number: 12,
    name: 'CI',
    title: 'Fix the footer',
    status: 'success',
    branch: 'main',
    sha: 'abcdef1234567',
    event: 'push',
    actor: 'mei',
    url: 'https://github.com/a/b/actions/runs/1',
    createdAt: '2026-01-02T00:00:00Z',
    durationSecs: 200,
    ...over,
  };
}

vi.mock('$lib/commands/forge', async (orig) => ({
  ...(await orig<typeof import('$lib/commands/forge')>()),
  listCiRuns: vi.fn(),
  listCiJobs: vi.fn().mockResolvedValue([
    {
      id: 'j1',
      name: 'build',
      stage: null,
      status: 'success',
      url: null,
      durationSecs: 60,
      steps: [{ number: 1, name: 'Checkout', status: 'success' }],
    },
    {
      id: 'j2',
      name: 'test',
      stage: null,
      status: 'failure',
      url: null,
      durationSecs: 90,
      steps: [
        { number: 1, name: 'Install', status: 'success' },
        { number: 2, name: 'Run tests', status: 'failure' },
      ],
    },
  ]),
  getCiJobLog: vi
    .fn()
    .mockResolvedValue('Installing\nrunning 3 tests\n##[error]assertion failed\nDone'),
  rerunCiRun: vi.fn().mockResolvedValue(undefined),
}));
vi.mock('$lib/commands/credentials', () => ({
  listAccounts: vi.fn().mockResolvedValue([]),
  listSshKeys: vi.fn().mockResolvedValue([]),
}));

import ChecksView from '$lib/components/ChecksView.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';
import { __resetPanelsStore } from '$lib/stores/panels.svelte';
import * as forge from '$lib/commands/forge';

function setup() {
  const repo = new RepoStore('/repo');
  repo.hasForge = true;
  repo.remotes = [{ name: 'origin', url: 'git@github.com:a/b.git' } as never];
  repo.status = { branch: 'main' } as never;
  render(ChecksView, { repo });
  return repo;
}

describe('ChecksView', () => {
  beforeEach(() => {
    localStorage.clear();
    __resetPanelsStore();
    vi.mocked(forge.listCiRuns).mockReset();
    vi.mocked(forge.listCiRuns).mockResolvedValue([
      run({ id: '2', number: 13, status: 'failure', title: 'Add checkout' }),
      run({ id: '1' }),
    ]);
  });

  it("lists this branch's runs, and all branches on request", async () => {
    setup();
    const list = await screen.findByRole('listbox', { name: 'Workflow runs' });
    const rows = within(list).getAllByRole('option');
    expect(rows).toHaveLength(2);
    expect(rows[0].textContent).toContain('Failed');
    expect(rows[0].textContent).toContain('Add checkout');
    expect(rows[0].textContent).toContain('CI #13');
    expect(rows[0].textContent).toContain('abcdef1');
    expect(vi.mocked(forge.listCiRuns)).toHaveBeenCalledWith('/repo', 'main');
    await fireEvent.click(screen.getByRole('radio', { name: 'All branches' }));
    await waitFor(() => expect(vi.mocked(forge.listCiRuns)).toHaveBeenCalledWith('/repo', null));
  });

  it("shows the selected run's jobs, failed steps and a job's log", async () => {
    setup();
    await screen.findByText('1 failed');
    expect(screen.getByText('Run tests')).toBeTruthy();
    // Passing jobs don't list their steps.
    expect(screen.queryByText('Checkout')).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: 'Log of test' }));
    const log = await screen.findByLabelText('Log of test');
    await waitFor(() => expect(log.textContent).toContain('assertion failed'));
    const err = log.querySelector('.err');
    expect(err?.textContent).toContain('##[error]assertion failed');
    expect(screen.getByRole('button', { name: 'First error' })).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: '← Jobs' }));
    expect(screen.getByText('Run tests')).toBeTruthy();
  });

  it('re-runs the failed jobs', async () => {
    setup();
    await fireEvent.click(await screen.findByRole('button', { name: 'Re-run failed' }));
    expect(vi.mocked(forge.rerunCiRun)).toHaveBeenCalledWith('/repo', '2', true);
    expect(screen.getByRole('button', { name: 'Open on GitHub' })).toBeTruthy();
  });

  it('asks to link an account when there is none', async () => {
    vi.mocked(forge.listCiRuns).mockRejectedValue({
      code: 'NO_ACCOUNT',
      message: 'No account',
      detail: null,
    });
    setup();
    expect(
      await screen.findByText("Link your GitHub account to see this repository's checks."),
    ).toBeTruthy();
  });
});

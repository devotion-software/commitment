import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';

vi.mock('$lib/commands/git', () => ({
  pullSettings: vi.fn(),
  setPullStrategy: vi.fn(),
}));

import * as git from '$lib/commands/git';
import PullStrategySetting from './PullStrategySetting.svelte';

const mocked = vi.mocked(git);

describe('PullStrategySetting', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mocked.pullSettings.mockResolvedValue({ effective: 'merge', repo: null, global: null });
  });

  it('shows what pulls do now, and that this repo follows the global setting', async () => {
    render(PullStrategySetting, { props: { path: '/r' } });
    const here = await screen.findByRole('combobox', { name: 'When pulling, in this repository' });
    expect(here).toHaveTextContent('As for all repositories (merge)');
    expect(
      screen.getByRole('combobox', { name: 'When pulling, in all repositories' }),
    ).toHaveTextContent("Git's default (merge)");
    expect(screen.getByText(/Pulls here now/)).toHaveTextContent('merge');
  });

  it('sets rebase for this repository, in its git config', async () => {
    mocked.setPullStrategy.mockResolvedValue({ effective: 'rebase', repo: 'rebase', global: null });
    render(PullStrategySetting, { props: { path: '/r' } });
    await fireEvent.click(
      await screen.findByRole('combobox', { name: 'When pulling, in this repository' }),
    );
    await fireEvent.mouseDown(screen.getByRole('option', { name: /^Rebase/ }));
    expect(mocked.setPullStrategy).toHaveBeenCalledWith('/r', 'repo', 'rebase');
    await waitFor(() => expect(screen.getByText(/Pulls here now/)).toHaveTextContent('rebase'));
  });

  it('clearing the repository setting goes back to the global one', async () => {
    mocked.pullSettings.mockResolvedValue({
      effective: 'fastForwardOnly',
      repo: 'fastForwardOnly',
      global: 'rebase',
    });
    mocked.setPullStrategy.mockResolvedValue({ effective: 'rebase', repo: null, global: 'rebase' });
    render(PullStrategySetting, { props: { path: '/r' } });
    await fireEvent.click(
      await screen.findByRole('combobox', { name: 'When pulling, in this repository' }),
    );
    await fireEvent.mouseDown(screen.getByRole('option', { name: /As for all repositories/ }));
    expect(mocked.setPullStrategy).toHaveBeenCalledWith('/r', 'repo', null);
  });
});

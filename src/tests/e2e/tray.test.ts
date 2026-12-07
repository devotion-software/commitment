/**
 * The menu bar popover's page (/tray): the open repository first with where
 * its branch stands, the others as rows that open them, and the actions.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import { invoke } from '@tauri-apps/api/core';
import TrayPage from '../../routes/tray/+page.svelte';

const mockInvoke = vi.mocked(invoke);

const repos = [
  {
    path: '/r/commitment',
    name: 'commitment',
    readable: true,
    branch: 'main',
    detached: false,
    hasUpstream: true,
    upstreamGone: false,
    merged: false,
    ahead: 2,
    behind: 1,
    changes: 3,
    open: true,
  },
  {
    path: '/r/api',
    name: 'api',
    readable: true,
    branch: 'fix/limits',
    detached: false,
    hasUpstream: true,
    upstreamGone: false,
    merged: false,
    ahead: 0,
    behind: 0,
    changes: 0,
    open: false,
  },
  {
    path: '/r/gone',
    name: 'gone',
    readable: false,
    branch: null,
    detached: false,
    hasUpstream: false,
    upstreamGone: false,
    merged: false,
    ahead: 0,
    behind: 0,
    changes: 0,
    open: false,
  },
];

describe('Menu bar popover', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    mockInvoke.mockImplementation(async (cmd: string) => (cmd === 'tray_repos' ? repos : null));
  });

  it('shows the open repository and where it stands, then the others', async () => {
    render(TrayPage);
    expect(await screen.findByText('Other repositories')).toBeInTheDocument();
    expect(screen.getByText('to push')).toBeInTheDocument();
    expect(screen.getByText('files changed', { exact: false })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /api/ })).toBeEnabled();
    expect(screen.getByRole('button', { name: /gone/ })).toBeDisabled();
  });

  it('a row opens its repository; Quit quits', async () => {
    render(TrayPage);
    await fireEvent.click(await screen.findByRole('button', { name: /api/ }));
    await waitFor(() =>
      expect(mockInvoke).toHaveBeenCalledWith('tray_action', { action: 'open', path: '/r/api' }),
    );
    await fireEvent.click(screen.getByRole('button', { name: 'Quit' }));
    expect(mockInvoke).toHaveBeenCalledWith('tray_action', { action: 'quit', path: null });
  });
});

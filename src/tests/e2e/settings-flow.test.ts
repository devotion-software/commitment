/**
 * End-to-end UI test for the unified settings page — driving the real
 * SettingsDialog with mocked IPC. Exercises section navigation and that a
 * preference toggle is persisted through the backend.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';

vi.mock('@tauri-apps/api/app', () => ({
  getVersion: vi.fn().mockResolvedValue('0.1.0'),
}));

import { invoke } from '@tauri-apps/api/core';
import SettingsDialog from '$lib/components/SettingsDialog.svelte';
import { __resetPreferencesStore } from '$lib/stores/preferences.svelte';
import { __resetKeybindingsStore } from '$lib/stores/keybindings.svelte';

const mockInvoke = vi.mocked(invoke);

describe('E2E: settings page', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    __resetPreferencesStore();
    __resetKeybindingsStore();
    // Preferences/keybindings load through get_setting; default to "unset".
    mockInvoke.mockResolvedValue(null);
  });

  it('opens on the General section and lists the nav', async () => {
    render(SettingsDialog, { props: { open: true } });
    // Heading + a General setting are visible.
    expect(await screen.findByRole('heading', { name: 'Settings' })).toBeInTheDocument();
    expect(screen.getByText('Restore Previous Session')).toBeInTheDocument();
    // Every section is reachable from the nav.
    for (const label of ['General', 'Appearance', 'Keyboard', 'Accounts', 'About']) {
      expect(screen.getByRole('button', { name: label })).toBeInTheDocument();
    }
  });

  it('switches to the Keyboard section and shows a bound command', async () => {
    render(SettingsDialog, { props: { open: true } });
    await fireEvent.click(screen.getByRole('button', { name: 'Keyboard' }));
    expect(await screen.findByText('Command Palette')).toBeInTheDocument();
    expect(screen.getByText('Open Repository')).toBeInTheDocument();
  });

  it('persists a preference toggle through the backend', async () => {
    render(SettingsDialog, { props: { open: true } });
    // Wait for prefs to load (defaults → restoreSession checked).
    const restoreCheckbox = (await screen.findByLabelText(
      'Restore Previous Session',
    )) as HTMLInputElement;
    expect(restoreCheckbox.checked).toBe(true);

    await fireEvent.click(restoreCheckbox);

    await waitFor(() =>
      expect(mockInvoke).toHaveBeenCalledWith(
        'set_setting',
        expect.objectContaining({ key: 'preferences' }),
      ),
    );
    // The persisted blob reflects the toggle.
    const call = mockInvoke.mock.calls.find((c) => c[0] === 'set_setting');
    expect(JSON.parse((call![1] as { value: string }).value).restoreSession).toBe(false);
  });

  it('shows the app version on the About section', async () => {
    render(SettingsDialog, { props: { open: true } });
    await fireEvent.click(screen.getByRole('button', { name: 'About' }));
    expect(await screen.findByText('Version 0.1.0')).toBeInTheDocument();
  });
});

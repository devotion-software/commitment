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

  it('opens on Appearance and lists every section in the nav', async () => {
    render(SettingsDialog, { props: { open: true } });
    expect(await screen.findByRole('heading', { name: 'Settings' })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Appearance' })).toBeInTheDocument();
    for (const label of [
      'Appearance',
      'Keyboard shortcuts',
      'Git',
      'Accounts',
      'Diff & editor',
      'Notifications',
      'General',
      'About',
    ]) {
      expect(screen.getByRole('button', { name: label })).toBeInTheDocument();
    }
  });

  it('switches to the Keyboard section and shows a bound command', async () => {
    render(SettingsDialog, { props: { open: true } });
    await fireEvent.click(screen.getByRole('button', { name: 'Keyboard shortcuts' }));
    expect(await screen.findByText('Command Palette')).toBeInTheDocument();
    expect(screen.getByText('Open Repository…')).toBeInTheDocument();
  });

  it('Git and Diff & editor hold their settings', async () => {
    render(SettingsDialog, { props: { open: true, section: 'git' } });
    expect(await screen.findByText('Confirm Before Discarding')).toBeInTheDocument();
    expect(screen.getByText('Show Commit Graph')).toBeInTheDocument();
    await fireEvent.click(screen.getByRole('button', { name: 'Diff & editor' }));
    expect(await screen.findByText('Diff Layout')).toBeInTheDocument();
  });

  it('Appearance: any installed font can be the interface or code font', async () => {
    mockInvoke.mockImplementation(async (cmd: string) =>
      cmd === 'list_fonts'
        ? [
            { name: 'Avenir Next', monospaced: false },
            { name: 'SF Mono', monospaced: true },
          ]
        : null,
    );
    render(SettingsDialog, { props: { open: true } });
    const pick = await screen.findByRole('combobox', { name: 'Any installed code font' });
    await fireEvent.click(pick);
    await fireEvent.mouseDown(await screen.findByRole('option', { name: 'SF Mono' }));
    await waitFor(() => {
      const last = mockInvoke.mock.calls.filter((c) => c[0] === 'set_setting').at(-1);
      const saved = JSON.parse((last![1] as { value: string }).value);
      expect(saved.codeFont).toBe('custom');
      expect(saved.codeFontCustom).toBe('SF Mono');
    });
    // Its own tile joins the suggestions, chosen.
    expect(await screen.findByRole('radio', { name: /SF Mono/ })).toHaveAttribute(
      'aria-checked',
      'true',
    );
  });

  it('persists a preference toggle through the backend', async () => {
    render(SettingsDialog, { props: { open: true, section: 'general' } });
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

  it('Appearance stores each choice as soon as it is made', async () => {
    render(SettingsDialog, { props: { open: true, section: 'appearance' } });
    const last = () =>
      JSON.parse(
        (
          mockInvoke.mock.calls.filter((c) => c[0] === 'set_setting').at(-1)![1] as {
            value: string;
          }
        ).value,
      );
    await fireEvent.click(await screen.findByRole('radio', { name: 'Violet' }));
    await waitFor(() => expect(last().accent).toBe('violet'));
    await fireEvent.click(screen.getByRole('radio', { name: 'Roomy' }));
    await waitFor(() => expect(last().density).toBe('roomy'));
    expect(screen.getByRole('radio', { name: 'Roomy' })).toHaveAttribute('aria-checked', 'true');
    expect(screen.getByLabelText('Live preview')).toBeInTheDocument();
  });

  it('Done closes the page', async () => {
    render(SettingsDialog, { props: { open: true } });
    await fireEvent.click(await screen.findByRole('button', { name: /Done/ }));
    expect(screen.queryByRole('heading', { name: 'Settings' })).toBeNull();
  });

  it('the command palette opens above Settings; Esc closes just the palette, and a command closes Settings first', async () => {
    const run = vi.fn();
    const { default: CommandPalette } = await import('$lib/components/CommandPalette.svelte');
    let settingsOpen = true;
    const settings = render(SettingsDialog, { props: { open: true } });
    const palette = render(CommandPalette, {
      props: {
        open: true,
        items: () => [{ id: 'x', title: 'Do the thing', group: 'Test', run }],
        onrun: () => {
          settingsOpen = false;
          void settings.rerender({ open: false });
        },
      },
    });
    const [dialog] = await screen.findAllByRole('dialog', { name: 'Command palette' });
    const layer = dialog.closest('[style*="z-index"]') as HTMLElement;
    expect(Number(layer.style.zIndex)).toBeGreaterThan(800);
    // Esc: the palette closes, Settings stays.
    await fireEvent.keyDown(window, { key: 'Escape' });
    expect(screen.queryAllByRole('dialog', { name: 'Command palette' })).toHaveLength(0);
    expect(screen.getByRole('heading', { name: 'Settings' })).toBeInTheDocument();
    // Running a command closes Settings, then runs it.
    await palette.rerender({ open: true });
    await fireEvent.click(await screen.findByText('Do the thing'));
    expect(settingsOpen).toBe(false);
    expect(run).toHaveBeenCalled();
  });

  it('Accounts explains how to register the OAuth application, for GitHub and GitLab', async () => {
    render(SettingsDialog, { props: { open: true, section: 'accounts' } });
    const help = await screen.findByText(/How to register the OAuth application on github.com/);
    const details = help.closest('details')!;
    expect(details).toHaveTextContent('Enable Device Flow');
    expect(details).toHaveTextContent('Authorization callback URL');
    expect(details.querySelector('a')).toHaveAttribute(
      'href',
      'https://github.com/settings/applications/new',
    );
    // GitLab: its form's fields, Device authorization grant included.
    await fireEvent.click(screen.getByRole('combobox', { name: 'OAuth provider' }));
    await fireEvent.mouseDown(await screen.findByRole('option', { name: 'GitLab' }));
    const lab = await screen.findByText(/How to register the OAuth application on gitlab.com/);
    const labDetails = lab.closest('details')!;
    for (const field of [
      'Name',
      'Redirect URI',
      'Confidential',
      'Device authorization grant',
      'Scopes',
    ])
      expect(labDetails).toHaveTextContent(field);
  });

  it('shows the app version on the About section', async () => {
    render(SettingsDialog, { props: { open: true } });
    await fireEvent.click(screen.getByRole('button', { name: 'About' }));
    expect(await screen.findByText('Version 0.1.0')).toBeInTheDocument();
  });

  it('Notifications lets each kind be turned on and off', async () => {
    const kinds = {
      ciFailed: true,
      ciPassed: false,
      newCommits: true,
      comments: true,
      newPr: false,
      prClosed: false,
    };
    mockInvoke.mockImplementation(async (cmd: string) =>
      cmd === 'get_notify_kinds' ? kinds : null,
    );
    render(SettingsDialog, { props: { open: true, section: 'notifications' } });
    const failed = await screen.findByLabelText('Pipeline failed');
    expect(failed).toBeChecked();
    expect(screen.getByLabelText('New commits to pull')).toBeChecked();
    expect(screen.getByLabelText('New pull requests')).not.toBeChecked();
    await fireEvent.click(failed);
    await waitFor(() =>
      expect(mockInvoke).toHaveBeenCalledWith('set_notify_kinds', {
        kinds: { ...kinds, ciFailed: false },
      }),
    );
  });
});

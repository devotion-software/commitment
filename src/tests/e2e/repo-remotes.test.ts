/**
 * Repository settings › Remotes: rename, change the URL and remove (after a
 * second click), and the Track dialog's upstream choice.
 */
import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent, within } from '@testing-library/svelte';
import type { BranchInfo } from '$lib/types';
import RepoSettingsDialog from '$lib/components/RepoSettingsDialog.svelte';
import TrackBranchDialog from '$lib/components/TrackBranchDialog.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';

function store() {
  const repo = new RepoStore('/repo');
  repo.remotes = [
    { name: 'origin', url: 'https://example.com/a.git' },
    { name: 'upstream', url: 'https://example.com/b.git' },
  ];
  vi.spyOn(repo, 'loadSecretRules').mockResolvedValue();
  vi.spyOn(repo, 'loadNotificationOptin').mockResolvedValue();
  return repo;
}

describe('Repository settings › Remotes', () => {
  it('edits a remote in place and removes one only on the second click', async () => {
    const repo = store();
    const edit = vi.spyOn(repo, 'editRemote').mockResolvedValue();
    const remove = vi.spyOn(repo, 'removeRemote').mockResolvedValue();
    render(RepoSettingsDialog, { props: { repo, open: true } });
    const edits = screen.getAllByRole('button', { name: 'Edit' });
    await fireEvent.click(edits[0]);
    const name = screen.getByRole('textbox', { name: 'Remote name' });
    await fireEvent.input(name, { target: { value: 'home' } });
    await fireEvent.input(screen.getByRole('textbox', { name: 'Remote URL' }), {
      target: { value: 'git@example.com:a.git' },
    });
    await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    expect(edit).toHaveBeenCalledWith('origin', 'home', 'git@example.com:a.git');

    const removeUpstream = screen.getAllByRole('button', { name: 'Remove' })[1];
    await fireEvent.click(removeUpstream);
    expect(remove).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole('button', { name: 'Remove upstream?' }));
    expect(remove).toHaveBeenCalledWith('upstream');
  });

  it('Track lists the remote branches and can stop tracking', async () => {
    const repo = store();
    const b = (shorthand: string, isRemote: boolean) =>
      ({ name: shorthand, shorthand, isRemote, isHead: false }) as BranchInfo;
    repo.branches = [b('main', false), b('origin/main', true), b('origin/HEAD', true)];
    const set = vi.spyOn(repo, 'setUpstream').mockResolvedValue();
    render(TrackBranchDialog, {
      props: { repo, branch: { name: 'main', upstream: 'origin/main' } },
    });
    const dialog = screen.getByRole('dialog', { name: 'Track a remote branch' });
    const save = within(dialog).getByRole('button', { name: 'Save' });
    expect(save).toBeDisabled();
    await fireEvent.click(within(dialog).getByRole('combobox', { name: 'Remote branch' }));
    const options = screen.getAllByRole('option').map((o) => o.textContent?.trim());
    expect(options).toContain('origin/main');
    expect(options).not.toContain('origin/HEAD');
    await fireEvent.mouseDown(screen.getByRole('option', { name: /Don’t track/ }));
    await fireEvent.click(save);
    expect(set).toHaveBeenCalledWith('main', null);
  });
});

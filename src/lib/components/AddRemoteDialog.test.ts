import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import AddRemoteDialog from './AddRemoteDialog.svelte';
import type { RepoStore } from '$lib/stores/repo.svelte';

function setup(remotes: { name: string; url: string }[] = [], addRemote = vi.fn()) {
  const repo = { remotes, addRemote } as unknown as RepoStore;
  const r = render(AddRemoteDialog, { props: { repo, open: true } });
  const name = screen.getByRole('textbox', { name: 'Name' }) as HTMLInputElement;
  const url = screen.getByRole('textbox', { name: 'Repository URL' }) as HTMLInputElement;
  const add = screen.getByRole('button', { name: 'Add remote' });
  return { ...r, repo, addRemote, name, url, add };
}

const dialog = () => screen.queryByRole('button', { name: 'Cancel' });

describe('AddRemoteDialog', () => {
  it('renders nothing while closed', () => {
    const repo = { remotes: [], addRemote: vi.fn() } as unknown as RepoStore;
    render(AddRemoteDialog, { props: { repo, open: false } });
    expect(screen.queryByText('Add remote')).toBeNull();
  });

  it('starts with origin and an empty URL, so Add is disabled', () => {
    const { name, url, add } = setup();
    expect(name.value).toBe('origin');
    expect(url.value).toBe('');
    expect(add).toBeDisabled();
  });

  it('adds the trimmed name and URL, then closes', async () => {
    const { name, url, add, addRemote } = setup([], vi.fn().mockResolvedValue(undefined));
    await fireEvent.input(name, { target: { value: '  upstream ' } });
    await fireEvent.input(url, { target: { value: ' git@github.com:acme/web.git ' } });
    expect(add).toBeEnabled();
    await fireEvent.click(add);
    expect(addRemote).toHaveBeenCalledWith('upstream', 'git@github.com:acme/web.git');
    await waitFor(() => expect(dialog()).toBeNull());
  });

  it('Enter in a field submits when the form is complete', async () => {
    const { url, addRemote } = setup([], vi.fn().mockResolvedValue(undefined));
    await fireEvent.keyDown(url, { key: 'Enter' });
    expect(addRemote).not.toHaveBeenCalled();
    await fireEvent.input(url, { target: { value: 'https://x/y.git' } });
    await fireEvent.keyDown(url, { key: 'Enter' });
    expect(addRemote).toHaveBeenCalledWith('origin', 'https://x/y.git');
  });

  it('refuses a name the repository already has, ignoring case', async () => {
    const { name, url, add } = setup([{ name: 'Origin', url: 'https://a/b.git' }]);
    await fireEvent.input(url, { target: { value: 'https://x/y.git' } });
    expect(screen.getByRole('alert')).toHaveTextContent('A remote named “origin” already exists.');
    expect(add).toBeDisabled();
    await fireEvent.keyDown(name, { key: 'Enter' });
    await fireEvent.input(name, { target: { value: 'fork' } });
    expect(screen.queryByRole('alert')).toBeNull();
    expect(add).toBeEnabled();
  });

  it('an empty name disables Add without a duplicate warning', async () => {
    const { name, url, add } = setup();
    await fireEvent.input(url, { target: { value: 'https://x/y.git' } });
    await fireEvent.input(name, { target: { value: '   ' } });
    expect(add).toBeDisabled();
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('shows the error and stays open when adding fails', async () => {
    const { url, add } = setup([], vi.fn().mockRejectedValue({ message: 'bad url' }));
    await fireEvent.input(url, { target: { value: 'nope' } });
    await fireEvent.click(add);
    expect(await screen.findByRole('alert')).toHaveTextContent('bad url');
    expect(screen.getByRole('button', { name: 'Add remote' })).toBeEnabled();
  });

  it('shows Adding… and locks the form while it runs', async () => {
    let finish!: () => void;
    const addRemote = vi.fn(() => new Promise<void>((r) => (finish = r)));
    const { url, add, name } = setup([], addRemote);
    await fireEvent.input(url, { target: { value: 'https://x/y.git' } });
    await fireEvent.click(add);
    expect(add).toHaveTextContent('Adding…');
    expect(add).toBeDisabled();
    expect(name).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Cancel' })).toBeDisabled();
    // Escape is ignored mid-add.
    await fireEvent.keyDown(name, { key: 'Escape' });
    expect(screen.getByText('Adding…')).toBeInTheDocument();
    finish();
    await waitFor(() => expect(screen.queryByText('Adding…')).toBeNull());
  });

  it('Cancel, Close and Escape close it', async () => {
    const a = setup();
    await fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(screen.queryByRole('button', { name: 'Cancel' })).toBeNull();
    a.unmount();

    const b = setup();
    await fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(screen.queryByRole('button', { name: 'Close' })).toBeNull();
    b.unmount();

    const c = setup();
    await fireEvent.keyDown(c.url, { key: 'Escape' });
    expect(screen.queryByRole('button', { name: 'Cancel' })).toBeNull();
  });
});

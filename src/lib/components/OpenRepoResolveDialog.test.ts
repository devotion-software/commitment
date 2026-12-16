import { describe, it, expect, vi, beforeAll, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import { invoke } from '@tauri-apps/api/core';
import type { Account } from '$lib/types';
import type { RemoteRepo } from '$lib/commands/forge';
import OpenRepoResolveDialog from './OpenRepoResolveDialog.svelte';
import { useAccounts, __resetAccountsStore } from '$lib/stores/accounts.svelte';
import { usePreferences, __resetPreferencesStore } from '$lib/stores/preferences.svelte';
import { __resetRemoteRepos } from '$lib/stores/remoteRepos.svelte';

const mockInvoke = vi.mocked(invoke);

beforeAll(() => {
  Element.prototype.scrollIntoView ??= vi.fn();
});

const me = {
  id: 'gh1',
  provider: 'github',
  host: 'github.com',
  username: 'jo',
  displayName: null,
  email: null,
  authType: 'oauth',
  createdAt: 0,
} as Account;

function remote(owner: string, name: string): RemoteRepo {
  return {
    owner,
    name,
    fullName: `${owner}/${name}`,
    description: null,
    private: false,
    httpsUrl: `https://github.com/${owner}/${name}.git`,
    sshUrl: `git@github.com:${owner}/${name}.git`,
    webUrl: `https://github.com/${owner}/${name}`,
    updatedAt: null,
  };
}

function setup(
  opts: {
    folder?: string;
    accounts?: Account[];
    repos?: RemoteRepo[];
    protocol?: 'https' | 'ssh';
    busy?: boolean;
  } = {},
) {
  useAccounts().accounts = opts.accounts ?? [];
  const prefs = usePreferences();
  prefs.current = { ...prefs.current, cloneProtocol: opts.protocol ?? 'https' };
  mockInvoke.mockImplementation(async (cmd: string) =>
    cmd === 'list_account_repos' ? (opts.repos ?? []) : undefined,
  );
  const props = {
    open: true,
    folder: opts.folder ?? '/Users/me/code/My_Site',
    parentRepo: null,
    busy: opts.busy ?? false,
    onInit: vi.fn(),
    onLink: vi.fn(),
    onUseParent: vi.fn(),
    onCancel: vi.fn(),
  };
  const r = render(OpenRepoResolveDialog, { props });
  return { ...r, props };
}

const linkChoice = () => screen.getByRole('button', { name: /Link to a remote repository/ });
const urlField = () => screen.getByPlaceholderText('https://… or git@…') as HTMLInputElement;
const linkButton = () => screen.getByRole('button', { name: /^Link(ing…)?$/ });

describe('OpenRepoResolveDialog', () => {
  beforeEach(() => {
    __resetAccountsStore();
    __resetPreferencesStore();
    __resetRemoteRepos();
    mockInvoke.mockReset();
  });

  it('offers to initialise, link to a remote, or open the parent', () => {
    setup();
    expect(screen.getByRole('button', { name: /Initialize a repository here/ })).toBeEnabled();
    expect(linkChoice()).toBeEnabled();
    expect(screen.getByRole('button', { name: /Open the parent repository/ })).toBeDisabled();
  });

  it('links to a URL typed in, HTTPS or SSH', async () => {
    const { props } = setup();
    await fireEvent.click(linkChoice());
    expect(screen.getByRole('heading', { name: 'Link to a remote repository' })).toBeVisible();
    expect(linkButton()).toBeDisabled();

    await fireEvent.input(urlField(), { target: { value: '  git@github.com:jo/site.git ' } });
    expect(linkButton()).toBeEnabled();
    await fireEvent.click(linkButton());
    expect(props.onLink).toHaveBeenCalledWith('git@github.com:jo/site.git');

    await fireEvent.input(urlField(), { target: { value: 'https://gitlab.com/jo/site' } });
    await fireEvent.click(linkButton());
    expect(props.onLink).toHaveBeenLastCalledWith('https://gitlab.com/jo/site');
  });

  it("won't link to something that isn't a URL, and says why", async () => {
    const { props } = setup();
    await fireEvent.click(linkChoice());
    await fireEvent.input(urlField(), { target: { value: 'my-site' } });
    expect(screen.getByRole('alert')).toHaveTextContent('Enter an HTTPS or SSH URL');
    expect(linkButton()).toBeDisabled();
    expect(props.onLink).not.toHaveBeenCalled();
  });

  it('picking one of your repositories fills in its URL', async () => {
    const { props } = setup({ accounts: [me], repos: [remote('jo', 'notes')] });
    await fireEvent.click(linkChoice());
    await waitFor(() => expect(screen.getAllByRole('option')).toHaveLength(1));
    await fireEvent.click(screen.getByRole('option'));
    expect(urlField().value).toBe('https://github.com/jo/notes.git');
    await fireEvent.click(linkButton());
    expect(props.onLink).toHaveBeenCalledWith('https://github.com/jo/notes.git');
  });

  it('suggests a repository whose name matches the folder, and starts with it', async () => {
    setup({
      accounts: [me],
      repos: [remote('acme', 'my-site'), remote('jo', 'notes'), remote('jo', 'my-site')],
      protocol: 'ssh',
    });
    // On the first screen: the link choice names it and is the main one.
    await waitFor(() => expect(linkChoice()).toHaveTextContent('Looks like jo/my-site'));
    expect(linkChoice()).toHaveAttribute('data-modal-confirm');

    await fireEvent.click(linkChoice());
    expect(urlField().value).toBe('git@github.com:jo/my-site.git');
    const picked = screen.getByRole('option', { selected: true });
    expect(picked).toHaveAttribute('title', 'jo/my-site');

    // Typed over it: the suggestion is offered again.
    await fireEvent.input(urlField(), { target: { value: 'https://elsewhere/x.git' } });
    await fireEvent.click(screen.getByRole('button', { name: /Suggested: jo\/my-site/ }));
    expect(urlField().value).toBe('git@github.com:jo/my-site.git');
  });

  it('with no match, initialising stays the main choice', async () => {
    setup({ accounts: [me], repos: [remote('jo', 'notes')] });
    await waitFor(() =>
      expect(mockInvoke).toHaveBeenCalledWith('list_account_repos', { accountId: 'gh1' }),
    );
    expect(linkChoice()).not.toHaveAttribute('data-modal-confirm');
    expect(screen.getByRole('button', { name: /Initialize a repository here/ })).toHaveAttribute(
      'data-modal-confirm',
    );
  });

  it('Enter in the URL field links', async () => {
    const { props } = setup();
    await fireEvent.click(linkChoice());
    await fireEvent.input(urlField(), { target: { value: 'https://github.com/jo/x.git' } });
    await fireEvent.keyDown(urlField(), { key: 'Enter' });
    expect(props.onLink).toHaveBeenCalledWith('https://github.com/jo/x.git');
  });

  it('the suggestion starts highlighted: Enter in the filter links to it', async () => {
    const { props } = setup({
      accounts: [me],
      repos: [remote('jo', 'notes'), remote('jo', 'my-site')],
    });
    await waitFor(() => expect(linkChoice()).toHaveTextContent('Looks like jo/my-site'));
    await fireEvent.click(linkChoice());
    const filter = screen.getByRole('textbox', { name: 'Filter your repositories' });
    expect(screen.getByRole('option', { selected: true })).toHaveClass('highlight');
    await fireEvent.keyDown(filter, { key: 'Enter' });
    expect(props.onLink).toHaveBeenCalledWith('https://github.com/jo/my-site.git');

    // ↑ to another one: Enter picks it, and a second Enter links.
    await fireEvent.keyDown(filter, { key: 'ArrowUp' });
    await fireEvent.keyDown(filter, { key: 'Enter' });
    expect(urlField().value).toBe('https://github.com/jo/notes.git');
    expect(props.onLink).toHaveBeenCalledTimes(1);
    await fireEvent.keyDown(filter, { key: 'Enter' });
    expect(props.onLink).toHaveBeenLastCalledWith('https://github.com/jo/notes.git');
  });

  it('Esc steps back from linking, then closes; Back does the same', async () => {
    const { props } = setup();
    await fireEvent.click(linkChoice());
    const dialog = () => document.querySelector('div.dialog') as HTMLElement;
    await fireEvent.keyDown(dialog(), { key: 'Escape' });
    expect(screen.getByRole('heading', { name: 'Not a Git repository' })).toBeInTheDocument();
    expect(props.onCancel).not.toHaveBeenCalled();

    await fireEvent.click(linkChoice());
    await fireEvent.click(screen.getByRole('button', { name: 'Back' }));
    expect(linkChoice()).toBeInTheDocument();

    await fireEvent.keyDown(dialog(), { key: 'Escape' });
    expect(props.onCancel).toHaveBeenCalled();
  });

  it('while linking, everything waits', async () => {
    const { rerender } = setup();
    await fireEvent.click(linkChoice());
    await fireEvent.input(urlField(), { target: { value: 'https://github.com/jo/x.git' } });
    await rerender({ busy: true });
    expect(linkButton()).toBeDisabled();
    expect(linkButton()).toHaveTextContent('Linking…');
    expect(urlField()).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Back' })).toBeDisabled();
  });
});

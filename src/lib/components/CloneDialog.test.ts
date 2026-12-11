import { describe, it, expect, vi, beforeAll, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import { invoke } from '@tauri-apps/api/core';
import type { Account } from '$lib/types';
import type { RemoteRepo } from '$lib/commands/forge';

vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn() }));

import { open as openDirDialog } from '@tauri-apps/plugin-dialog';
import CloneDialog, * as cloneDialogModule from './CloneDialog.svelte';

// A `<script module>` export: plain tsc only knows a .svelte file's default.
const { __clearCloneRepoCache } = cloneDialogModule as unknown as {
  __clearCloneRepoCache: () => void;
};
import { useAccounts, __resetAccountsStore } from '$lib/stores/accounts.svelte';
import { usePreferences, __resetPreferencesStore } from '$lib/stores/preferences.svelte';

const mockInvoke = vi.mocked(invoke);
const mockOpenDir = vi.mocked(openDirDialog);

beforeAll(() => {
  Element.prototype.scrollIntoView ??= vi.fn();
});

function account(id: string, username: string, provider: Account['provider'] = 'github'): Account {
  return {
    id,
    provider,
    host: provider === 'gitlab' ? 'gitlab.com' : 'github.com',
    username,
    displayName: null,
    email: null,
    authType: 'oauth',
    createdAt: 0,
  } as Account;
}

function remote(owner: string, name: string, extra: Partial<RemoteRepo> = {}): RemoteRepo {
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
    ...extra,
  };
}

type Handlers = Record<string, (args: Record<string, unknown>) => unknown>;

function mockBackend(handlers: Handlers) {
  mockInvoke.mockImplementation(async (cmd: string, args?: unknown) => {
    const h = handlers[cmd];
    if (!h) return undefined;
    return h((args ?? {}) as Record<string, unknown>);
  });
}

function setup(opts: { accounts?: Account[]; location?: string; protocol?: 'https' | 'ssh' } = {}) {
  useAccounts().accounts = opts.accounts ?? [];
  const prefs = usePreferences();
  prefs.current = {
    ...prefs.current,
    cloneLocation: opts.location ?? '/Users/me/code',
    cloneProtocol: opts.protocol ?? 'https',
  };
  const onCloned = vi.fn();
  const r = render(CloneDialog, { props: { open: true, onCloned } });
  const url = screen.getByPlaceholderText('https://github.com/owner/repo.git') as HTMLInputElement;
  const location = screen.getByPlaceholderText('Parent folder for the clone') as HTMLInputElement;
  const folder = screen.getByPlaceholderText('repo') as HTMLInputElement;
  const clone = () => screen.getByRole('button', { name: /^Clon(e|ing)/ });
  return { ...r, onCloned, url, location, folder, clone };
}

const repoOptions = () => screen.queryAllByRole('option');
const highlighted = () => repoOptions().find((o) => o.classList.contains('highlight'));

describe('CloneDialog', () => {
  beforeEach(() => {
    __resetAccountsStore();
    __resetPreferencesStore();
    __clearCloneRepoCache();
    mockInvoke.mockReset();
    mockOpenDir.mockReset();
  });

  describe('by URL', () => {
    it('starts at the default location and derives the folder from the URL', async () => {
      const { url, location, folder, clone } = setup();
      expect(location.value).toBe('/Users/me/code');
      expect(clone()).toBeDisabled();
      // No accounts: the URL field is the first thing, and there's no list.
      expect(screen.queryByRole('listbox')).toBeNull();
      await fireEvent.input(url, { target: { value: 'git@github.com:acme/web-app.git' } });
      expect(folder.value).toBe('web-app');
      expect(screen.getByText('/Users/me/code/web-app')).toBeInTheDocument();
      await fireEvent.input(url, { target: { value: 'https://gitlab.com/group/sub/tool/' } });
      expect(folder.value).toBe('tool');
      expect(clone()).toBeEnabled();
    });

    it('clones into location/folder and reports the path', async () => {
      mockBackend({ clone_repo: () => '/Users/me/code/web' });
      const { url, location, clone, onCloned } = setup();
      await fireEvent.input(location, { target: { value: '/Users/me/code//' } });
      await fireEvent.input(url, { target: { value: '  https://github.com/acme/web.git ' } });
      await fireEvent.click(clone());
      expect(mockInvoke).toHaveBeenCalledWith('clone_repo', {
        url: 'https://github.com/acme/web.git',
        dest: '/Users/me/code/web',
      });
      await waitFor(() => expect(onCloned).toHaveBeenCalledWith('/Users/me/code/web'));
      await waitFor(() => expect(screen.queryByText('Clone repository')).toBeNull());
    });

    it('keeps a folder name the user typed when the URL changes', async () => {
      const { url, folder } = setup();
      await fireEvent.input(url, { target: { value: 'https://github.com/acme/web.git' } });
      await fireEvent.input(folder, { target: { value: 'my-web' } });
      await fireEvent.input(url, { target: { value: 'https://github.com/acme/api.git' } });
      expect(folder.value).toBe('my-web');
    });

    it('needs a URL, a location and a folder', async () => {
      const { url, location, folder, clone } = setup();
      await fireEvent.input(url, { target: { value: 'https://github.com/acme/web.git' } });
      expect(clone()).toBeEnabled();
      await fireEvent.input(folder, { target: { value: '' } });
      expect(clone()).toBeDisabled();
      await fireEvent.input(folder, { target: { value: 'web' } });
      await fireEvent.input(location, { target: { value: '' } });
      expect(clone()).toBeDisabled();
      // Enter does nothing while incomplete.
      await fireEvent.keyDown(url, { key: 'Enter' });
      expect(mockInvoke).not.toHaveBeenCalledWith('clone_repo', expect.anything());
    });

    it('Enter in the URL field clones', async () => {
      mockBackend({ clone_repo: () => '/x' });
      const { url } = setup();
      await fireEvent.input(url, { target: { value: 'https://github.com/acme/web.git' } });
      await fireEvent.keyDown(url, { key: 'Enter' });
      await waitFor(() =>
        expect(mockInvoke).toHaveBeenCalledWith('clone_repo', expect.objectContaining({})),
      );
    });

    it('Enter in the folder field clones', async () => {
      mockBackend({ clone_repo: () => '/x' });
      const { url, folder } = setup();
      await fireEvent.input(url, { target: { value: 'https://github.com/acme/web.git' } });
      await fireEvent.input(folder, { target: { value: 'site' } });
      await fireEvent.keyDown(folder, { key: 'Enter' });
      await waitFor(() =>
        expect(mockInvoke).toHaveBeenCalledWith('clone_repo', {
          url: 'https://github.com/acme/web.git',
          dest: '/Users/me/code/site',
        }),
      );
    });

    it('⌘Enter clones from any field', async () => {
      mockBackend({ clone_repo: () => '/x' });
      const { url, location } = setup();
      await fireEvent.input(url, { target: { value: 'https://github.com/acme/web.git' } });
      await fireEvent.keyDown(location, { key: 'Enter', metaKey: true });
      await waitFor(() =>
        expect(mockInvoke).toHaveBeenCalledWith('clone_repo', {
          url: 'https://github.com/acme/web.git',
          dest: '/Users/me/code/web',
        }),
      );
    });

    it('shows the error and stays open when the clone fails', async () => {
      mockBackend({
        clone_repo: () => {
          throw { message: 'Authentication failed' };
        },
      });
      const { url, clone, onCloned } = setup();
      await fireEvent.input(url, { target: { value: 'https://github.com/acme/web.git' } });
      await fireEvent.click(clone());
      expect(await screen.findByRole('alert')).toHaveTextContent('Authentication failed');
      expect(onCloned).not.toHaveBeenCalled();
      expect(clone()).toHaveTextContent('Clone');
      expect(clone()).toBeEnabled();
    });

    it('shows Cloning… and locks the form while it runs; Escape is ignored', async () => {
      let finish!: (p: string) => void;
      mockInvoke.mockImplementation(
        (cmd: string) =>
          new Promise((r) => {
            if (cmd === 'clone_repo') finish = r as (p: string) => void;
            else r(undefined);
          }),
      );
      const { url, clone, onCloned } = setup();
      await fireEvent.input(url, { target: { value: 'https://github.com/acme/web.git' } });
      await fireEvent.click(clone());
      expect(clone()).toHaveTextContent('Cloning…');
      expect(clone()).toBeDisabled();
      expect(url).toBeDisabled();
      expect(screen.getByRole('button', { name: 'Close' })).toBeDisabled();
      await fireEvent.keyDown(url, { key: 'Escape' });
      expect(screen.getByText('Clone repository')).toBeInTheDocument();
      finish('/Users/me/code/web');
      await waitFor(() => expect(onCloned).toHaveBeenCalledWith('/Users/me/code/web'));
    });

    it('shows how far the clone has got', async () => {
      const { listen } = await import('@tauri-apps/api/event');
      let report!: (e: { payload: { received: number; total: number } }) => void;
      const stop = vi.fn();
      vi.mocked(listen).mockImplementationOnce(async (_name, handler) => {
        report = handler as typeof report;
        return stop;
      });
      let finish!: (p: string) => void;
      mockInvoke.mockImplementation(
        (cmd: string) =>
          new Promise((r) => {
            if (cmd === 'clone_repo') finish = r as (p: string) => void;
            else r(undefined);
          }),
      );
      const { url, clone, onCloned } = setup();
      await fireEvent.input(url, { target: { value: 'https://github.com/acme/web.git' } });
      await fireEvent.click(clone());
      await waitFor(() => expect(report).toBeTypeOf('function'));
      report({ payload: { received: 450, total: 1000 } });
      await waitFor(() => expect(clone()).toHaveTextContent('Cloning… 45%'));
      finish('/Users/me/code/web');
      await waitFor(() => expect(onCloned).toHaveBeenCalled());
      expect(stop).toHaveBeenCalled();
    });

    it('Browse… picks the location from a folder dialog', async () => {
      mockOpenDir.mockResolvedValueOnce('/Volumes/work');
      const { location } = setup();
      await fireEvent.click(screen.getByRole('button', { name: /Browse/ }));
      expect(mockOpenDir).toHaveBeenCalledWith(
        expect.objectContaining({ directory: true, multiple: false }),
      );
      await waitFor(() => expect(location.value).toBe('/Volumes/work'));
      // Cancelling the dialog leaves it alone.
      mockOpenDir.mockResolvedValueOnce(null);
      await fireEvent.click(screen.getByRole('button', { name: /Browse/ }));
      await Promise.resolve();
      expect(location.value).toBe('/Volumes/work');
    });

    it('Cancel, Close and Escape close the dialog', async () => {
      const a = setup();
      await fireEvent.click(screen.getByRole('button', { name: /Cancel/ }));
      await waitFor(() => expect(screen.queryByText('Clone repository')).toBeNull());
      a.unmount();
      const b = setup();
      await fireEvent.click(screen.getByRole('button', { name: 'Close' }));
      await waitFor(() => expect(screen.queryByText('Clone repository')).toBeNull());
      b.unmount();
      const c = setup();
      await fireEvent.keyDown(c.url, { key: 'Escape' });
      await waitFor(() => expect(screen.queryByText('Clone repository')).toBeNull());
    });

    it('loads accounts when none are known yet', async () => {
      mockBackend({ list_accounts: () => [], list_ssh_keys: () => [], get_setting: () => null });
      setup();
      await waitFor(() => expect(mockInvoke).toHaveBeenCalledWith('list_accounts', undefined));
    });
  });

  describe('your repositories', () => {
    const me = account('gh1', 'jo');

    function withRepos(repos: Record<string, RemoteRepo[] | Error>) {
      mockBackend({
        list_account_repos: ({ accountId }) => {
          const r = repos[accountId as string];
          if (r instanceof Error) throw { message: r.message };
          return r ?? [];
        },
        clone_repo: ({ dest }) => dest,
      });
    }

    it('lists your repositories first, then each owner, under headings', async () => {
      withRepos({
        gh1: [
          remote('acme', 'web', { description: 'The website', private: true }),
          remote('jo', 'dotfiles'),
          remote('beta', 'tool'),
        ],
      });
      setup({ accounts: [me, account('gen', 'x', 'generic')] });
      await waitFor(() => expect(repoOptions()).toHaveLength(3));
      expect(mockInvoke).toHaveBeenCalledWith('list_account_repos', { accountId: 'gh1' });
      // The generic account isn't asked.
      expect(mockInvoke).not.toHaveBeenCalledWith('list_account_repos', { accountId: 'gen' });
      const list = screen.getByRole('listbox', { name: 'Your repositories' });
      const groups = Array.from(list.querySelectorAll('.group')).map((g) => g.textContent);
      expect(groups).toEqual(['jo', 'acme', 'beta']);
      expect(repoOptions().map((o) => o.querySelector('.repo-name')?.textContent)).toEqual([
        'dotfiles',
        'web',
        'tool',
      ]);
      expect(screen.getByText('The website')).toBeInTheDocument();
      expect(screen.getByTitle('Private')).toBeInTheDocument();
      // The filter has focus.
      expect(screen.getByRole('textbox', { name: 'Filter your repositories' })).toHaveAttribute(
        'autofocus',
      );
    });

    it('picking a repository fills the URL and folder (over HTTPS by default)', async () => {
      withRepos({ gh1: [remote('jo', 'dotfiles')] });
      const { url, folder, clone, onCloned } = setup({ accounts: [me] });
      await waitFor(() => expect(repoOptions()).toHaveLength(1));
      await fireEvent.click(repoOptions()[0]);
      expect(url.value).toBe('https://github.com/jo/dotfiles.git');
      expect(folder.value).toBe('dotfiles');
      expect(repoOptions()[0]).toHaveAttribute('aria-selected', 'true');
      await fireEvent.click(clone());
      expect(mockInvoke).toHaveBeenCalledWith('clone_repo', {
        url: 'https://github.com/jo/dotfiles.git',
        dest: '/Users/me/code/dotfiles',
      });
      await waitFor(() => expect(onCloned).toHaveBeenCalledWith('/Users/me/code/dotfiles'));
    });

    it('uses the SSH URL when Settings say so', async () => {
      withRepos({ gh1: [remote('jo', 'dotfiles')] });
      const { url } = setup({ accounts: [me], protocol: 'ssh' });
      await waitFor(() => expect(repoOptions()).toHaveLength(1));
      await fireEvent.click(repoOptions()[0]);
      expect(url.value).toBe('git@github.com:jo/dotfiles.git');
    });

    it('typing in the URL field un-picks the repository', async () => {
      withRepos({ gh1: [remote('jo', 'dotfiles')] });
      const { url } = setup({ accounts: [me] });
      await waitFor(() => expect(repoOptions()).toHaveLength(1));
      await fireEvent.click(repoOptions()[0]);
      await fireEvent.input(url, { target: { value: 'https://elsewhere/x.git' } });
      expect(repoOptions()[0]).toHaveAttribute('aria-selected', 'false');
    });

    it('the filter narrows the list; arrows move the highlight and Enter picks', async () => {
      withRepos({
        gh1: [remote('jo', 'alpha'), remote('jo', 'beta'), remote('jo', 'gamma')],
      });
      const { url } = setup({ accounts: [me] });
      await waitFor(() => expect(repoOptions()).toHaveLength(3));
      const filter = screen.getByRole('textbox', { name: 'Filter your repositories' });
      expect(highlighted()).toHaveTextContent('alpha');
      await fireEvent.keyDown(filter, { key: 'ArrowDown' });
      await fireEvent.keyDown(filter, { key: 'ArrowDown' });
      await fireEvent.keyDown(filter, { key: 'ArrowDown' });
      expect(highlighted()).toHaveTextContent('gamma');
      await fireEvent.keyDown(filter, { key: 'ArrowUp' });
      expect(highlighted()).toHaveTextContent('beta');
      await fireEvent.keyDown(filter, { key: 'Enter' });
      expect(url.value).toBe('https://github.com/jo/beta.git');

      await fireEvent.input(filter, { target: { value: 'gam' } });
      expect(repoOptions()).toHaveLength(1);
      expect(highlighted()).toHaveTextContent('gamma');
      await fireEvent.input(filter, { target: { value: 'zzz' } });
      expect(repoOptions()).toHaveLength(0);
      expect(screen.getByText('No repositories match “zzz”.')).toBeInTheDocument();
      // Nothing to move to or pick.
      await fireEvent.keyDown(filter, { key: 'ArrowDown' });
      await fireEvent.keyDown(filter, { key: 'Enter' });
      expect(url.value).toBe('https://github.com/jo/beta.git');
    });

    it('says when an account has no repositories', async () => {
      withRepos({ gh1: [] });
      setup({ accounts: [me] });
      expect(await screen.findByText('No repositories found.')).toBeInTheDocument();
    });

    it('shows a spinner while loading', async () => {
      let finish!: (r: RemoteRepo[]) => void;
      mockInvoke.mockImplementation(
        (cmd: string) =>
          new Promise((r) => {
            if (cmd === 'list_account_repos') finish = r as (x: RemoteRepo[]) => void;
            else r(undefined);
          }),
      );
      setup({ accounts: [me] });
      expect(await screen.findByText(/Finding your repositories/)).toBeInTheDocument();
      finish([remote('jo', 'dotfiles')]);
      await waitFor(() => expect(repoOptions()).toHaveLength(1));
    });

    it('with several accounts, names the account in each heading and reports failures', async () => {
      const lab = account('gl1', 'jo-lab', 'gitlab');
      withRepos({ gh1: [remote('jo', 'dotfiles')], gl1: new Error('401 Unauthorized') });
      setup({ accounts: [me, lab] });
      await waitFor(() => expect(repoOptions()).toHaveLength(1));
      expect(screen.getByText('jo · jo on github.com')).toBeInTheDocument();
      expect(
        await screen.findByText("Couldn't list jo-lab on gitlab.com: 401 Unauthorized"),
      ).toBeInTheDocument();
    });

    it('remembers the list for the session', async () => {
      withRepos({ gh1: [remote('jo', 'dotfiles')] });
      const a = setup({ accounts: [me] });
      await waitFor(() => expect(repoOptions()).toHaveLength(1));
      a.unmount();
      mockInvoke.mockClear();
      setup({ accounts: [me] });
      expect(repoOptions()).toHaveLength(1);
      expect(mockInvoke).not.toHaveBeenCalledWith('list_account_repos', expect.anything());
    });
  });
});

/**
 * The commit composer (SPEC §3.5): one message field (summary + description),
 * then who the commit is by, a co-author button and Commit.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, within } from '@testing-library/svelte';
import { tick } from 'svelte';
import type { RepoStatus, Account } from '$lib/types';

vi.mock('$lib/commands/credentials', () => ({
  listAccounts: vi.fn().mockResolvedValue([]),
  accountOrgs: vi.fn().mockResolvedValue([]),
}));
vi.mock('$lib/commands/git', async (orig) => ({
  ...(await orig<typeof import('$lib/commands/git')>()),
  commitTemplate: vi.fn().mockResolvedValue(null),
  contributors: vi.fn().mockResolvedValue([
    { name: 'Tom Ellis', email: 'tom@acme.com', commits: 12 },
    { name: 'Priya Shah', email: 'priya@acme.com', commits: 30 },
  ]),
  getCommit: vi.fn().mockResolvedValue({
    oid: 'c0ffee'.padEnd(40, '0'),
    shortOid: 'c0ffee0',
    summary: 'Add address step',
    body: 'Collect it in one step.',
    author: 'Priya Shah',
    authorEmail: 'priya@acme.com',
    timestamp: 0,
    parents: [],
  }),
}));

import * as gitCommands from '$lib/commands/git';
import { usePreferences, __resetPreferencesStore } from '$lib/stores/preferences.svelte';
import CommitComposer from '$lib/components/changes/CommitComposer.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';
import { useAccounts } from '$lib/stores/accounts.svelte';

const entry = (path: string) => ({
  path,
  origPath: null,
  status: 'modified' as const,
  staged: true,
  unstaged: false,
  additions: 1,
  deletions: 0,
});

function setup() {
  const repo = new RepoStore('/work/acme-web');
  repo.status = {
    branch: 'main',
    upstream: 'origin/main',
    ahead: 0,
    behind: 0,
    detached: false,
    staged: [entry('a.ts'), entry('b.ts')],
    unstaged: [],
  } as RepoStatus;
  repo.remotes = [{ name: 'origin', url: 'git@github.com:acme/web.git' }];
  repo.identity = { name: 'Priya Shah', email: 'priya@acme.com' };
  const commit = vi.spyOn(repo, 'commit').mockResolvedValue(true);
  const onBackToFiles = vi.fn();
  const onManageAccounts = vi.fn();
  render(CommitComposer, { props: { repo, onBackToFiles, onManageAccounts } });
  const summary = screen.getByRole('textbox', { name: 'Commit summary' });
  return { repo, commit, summary, onBackToFiles, onManageAccounts };
}

describe('CommitComposer', () => {
  beforeEach(() => {
    localStorage.clear();
    useAccounts().accounts = [];
    useAccounts().orgs = {};
  });

  it('⏎ in the summary opens the description; ⌘⏎ commits summary + description', async () => {
    const { commit, summary, onBackToFiles } = setup();
    expect(screen.queryByRole('textbox', { name: 'Commit description' })).toBeNull();
    await fireEvent.input(summary, { target: { value: 'Add address step' } });
    await fireEvent.keyDown(summary, { key: 'Enter' });
    await tick();
    const desc = screen.getByRole('textbox', { name: 'Commit description' });
    expect(document.activeElement).toBe(desc);
    await fireEvent.input(desc, { target: { value: 'Collect it in one step.' } });
    await fireEvent.keyDown(desc, { key: 'Enter', metaKey: true });
    expect(commit).toHaveBeenCalledWith(
      'Add address step\n\nCollect it in one step.',
      false,
      null,
      true,
    );
    await tick();
    expect(onBackToFiles).toHaveBeenCalled();
  });

  it('⌘⏎ from the keymap commits when there is a summary, else focuses it', async () => {
    const { repo, commit, summary } = setup();
    repo.requests.send('commit', 'staged');
    await tick();
    expect(commit).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(summary);
    await fireEvent.input(summary, { target: { value: 'Fix the cart' } });
    repo.requests.send('commit', 'staged');
    await tick();
    await tick();
    expect(commit).toHaveBeenCalledWith('Fix the cart', false, null, true);
  });

  it('Tab out of the message goes on to the next panel; ⇧Tab from the summary back to the files', async () => {
    const { summary, onBackToFiles } = setup();
    await fireEvent.keyDown(summary, { key: 'Tab', shiftKey: true });
    expect(onBackToFiles).toHaveBeenCalledTimes(1);
    // Without onTabOut, Tab is left alone.
    const plain = new KeyboardEvent('keydown', { key: 'Tab', bubbles: true, cancelable: true });
    summary.dispatchEvent(plain);
    expect(plain.defaultPrevented).toBe(false);
  });

  it('with onTabOut, Tab from the summary (description closed) calls it', async () => {
    const repo = new RepoStore('/work/acme-web');
    repo.identity = { name: 'Priya Shah', email: 'priya@acme.com' };
    const onTabOut = vi.fn();
    render(CommitComposer, { props: { repo, onTabOut } });
    const summary = screen.getByRole('textbox', { name: 'Commit summary' });
    await fireEvent.keyDown(summary, { key: 'Tab' });
    expect(onTabOut).toHaveBeenCalledTimes(1);
  });

  it('counts the summary against 72 and warns past it, without blocking', async () => {
    const { summary } = setup();
    await fireEvent.input(summary, { target: { value: 'x'.repeat(80) } });
    const counter = screen.getByText('80 / 72');
    expect(counter).toHaveClass('over');
    expect(screen.getByRole('button', { name: /Commit 2 files/ })).toBeEnabled();
  });

  it('shows what a failing hook printed, and can commit skipping hooks', async () => {
    const { repo, commit, summary } = setup();
    await fireEvent.input(summary, { target: { value: 'Add address step' } });
    repo.hookFailure = {
      hook: 'pre-commit',
      message: 'The pre-commit hook stopped it.',
      output: 'src/a.ts\n  3:1  error  no-unused-vars',
    };
    await tick();
    const box = screen.getByRole('alert');
    expect(box).toHaveTextContent('The pre-commit hook stopped it. Nothing was committed.');
    expect(within(box).getByLabelText('What the pre-commit hook printed')).toHaveTextContent(
      'no-unused-vars',
    );
    commit.mockResolvedValueOnce(false);
    await fireEvent.click(within(box).getByRole('button', { name: 'Try again' }));
    expect(commit).toHaveBeenCalledWith('Add address step', false, null, true);
    await fireEvent.click(
      within(box).getByRole('button', { name: /Commit anyway, skipping hooks/ }),
    );
    expect(commit).toHaveBeenLastCalledWith('Add address step', true, null, false);
  });

  it('shows the git-config identity when no account is chosen', () => {
    setup();
    const chip = screen.getByRole('button', { name: /Priya Shah/ });
    expect(chip).toHaveTextContent('git config');
    expect(chip).toHaveTextContent('priya@acme.com');
  });

  it('with no git identity, asks for a name and email before committing', async () => {
    const { repo, commit, summary } = setup();
    repo.identity = null;
    repo.identityChecked = true;
    await tick();
    const form = screen.getByRole('form', { name: 'Who you commit as' });
    expect(form).toHaveTextContent("Git doesn't know who you are yet.");
    await fireEvent.input(summary, { target: { value: 'Add address step' } });
    expect(screen.getByRole('button', { name: /Commit 2 files/ })).toBeDisabled();
    await fireEvent.keyDown(summary, { key: 'Enter', metaKey: true });
    expect(commit).not.toHaveBeenCalled();

    const save = vi.spyOn(repo, 'setIdentity').mockImplementation(async (name, email) => {
      repo.identity = { name, email };
    });
    const saveBtn = within(form).getByRole('button', { name: 'Save' });
    expect(saveBtn).toBeDisabled();
    await fireEvent.input(within(form).getByRole('textbox', { name: 'Name' }), {
      target: { value: 'Ada Lovelace' },
    });
    await fireEvent.input(within(form).getByRole('textbox', { name: 'Email' }), {
      target: { value: 'ada@example.com' },
    });
    await fireEvent.click(saveBtn);
    expect(save).toHaveBeenCalledWith('Ada Lovelace', 'ada@example.com', true);
    await tick();
    expect(screen.queryByRole('form', { name: 'Who you commit as' })).toBeNull();
    expect(screen.getByRole('button', { name: /Commit 2 files/ })).toBeEnabled();
  });

  it('the account menu opens upwards, 1–9 pick, and the choice is remembered', async () => {
    const work: Account = {
      id: 'acc-work',
      provider: 'github',
      host: 'github.com',
      username: 'priya',
      displayName: 'Priya Shah',
      email: 'priya@acme.com',
      authType: 'oauth',
      createdAt: 0,
    };
    useAccounts().accounts = [work];
    const { repo } = setup();
    await fireEvent.click(screen.getByRole('button', { name: /Priya Shah/ }));
    const menu = screen.getByRole('menu', { name: 'Commit as' });
    expect(within(menu).getAllByRole('menuitemradio')).toHaveLength(2);
    await fireEvent.keyDown(menu, { key: '2' });
    expect(repo.commitAuthorId).toBe('acc-work');
    expect(screen.queryByRole('menu')).toBeNull();
    // Remembered for this repo.
    expect(new RepoStore('/work/acme-web').commitAuthorId).toBe('acc-work');
  });

  it('warns when the chosen account is on a different host from the remote', async () => {
    useAccounts().accounts = [
      {
        id: 'acc-lab',
        provider: 'gitlab',
        host: 'gitlab.com',
        username: 'ps',
        displayName: 'P. Shah',
        email: 'pshah@lab.ac.uk',
        authType: 'pat',
        createdAt: 0,
      },
    ];
    const { repo } = setup();
    repo.setCommitAuthor('acc-lab');
    await tick();
    expect(screen.getByRole('note')).toHaveTextContent(
      "This repo's remote is github.com/acme. Commits from pshah@lab.ac.uk won't be linked to an account on github.com",
    );
  });

  it("warns when a personal account isn't in the repo's organisation", async () => {
    useAccounts().accounts = [
      {
        id: 'acc-me',
        provider: 'github',
        host: 'github.com',
        username: 'priya-dev',
        displayName: 'Priya',
        email: 'priya.dev@gmail.com',
        authType: 'oauth',
        createdAt: 0,
        label: 'Personal',
      },
    ];
    const { repo } = setup();
    repo.setCommitAuthor('acc-me');
    await tick();
    await tick();
    expect(await screen.findByRole('note')).toHaveTextContent(
      "This repo's remote is github.com/acme. Commits from priya.dev@gmail.com won't be linked to your Acme profile.",
    );
    // The chip shows the account's type.
    expect(screen.getByRole('button', { name: /Personal/ })).toBeInTheDocument();
  });

  it('a work account in the organisation shows no warning and its type and org', async () => {
    const creds = await import('$lib/commands/credentials');
    vi.mocked(creds.accountOrgs).mockResolvedValueOnce(['acme']);
    useAccounts().accounts = [
      {
        id: 'acc-work2',
        provider: 'github',
        host: 'github.com',
        username: 'priya',
        displayName: 'Priya Shah',
        email: 'priya@acme.com',
        authType: 'oauth',
        createdAt: 0,
        label: 'Work',
      },
    ];
    const { repo } = setup();
    repo.setCommitAuthor('acc-work2');
    await tick();
    await tick();
    expect(screen.queryByRole('note')).toBeNull();
    const chip = screen.getByRole('button', { name: /Priya Shah/ });
    expect(chip.getAttribute('title')).toContain('Work · GitHub acme');
  });

  it('Add co-author inserts a Co-authored-by trailer, skipping the author', async () => {
    setup();
    await fireEvent.click(screen.getByRole('button', { name: 'Add co-author' }));
    await tick();
    await tick();
    const picker = screen.getByRole('dialog', { name: 'Add co-author' });
    expect(within(picker).queryByText('Priya Shah')).toBeNull();
    await fireEvent.click(within(picker).getByText('Tom Ellis'));
    await tick();
    const desc = screen.getByRole('textbox', { name: 'Commit description' }) as HTMLTextAreaElement;
    expect(desc.value).toBe('Co-authored-by: Tom Ellis <tom@acme.com>');
  });

  it('Manage accounts… opens Settings', async () => {
    const { onManageAccounts } = setup();
    await fireEvent.click(screen.getByRole('button', { name: /Priya Shah/ }));
    await fireEvent.click(screen.getByRole('menuitem', { name: /Manage accounts/ }));
    expect(onManageAccounts).toHaveBeenCalled();
  });

  it('Amend fills in the last message, warns when it’s pushed, and gives the draft back when turned off', async () => {
    const { repo, summary } = setup();
    const amend = vi.spyOn(repo, 'amend').mockResolvedValue(true);
    await fireEvent.input(summary, { target: { value: 'Half-written' } });
    await fireEvent.click(screen.getByRole('checkbox', { name: 'Amend' }));
    await vi.waitFor(() => expect(summary).toHaveValue('Add address step'));
    expect(screen.getByRole('textbox', { name: 'Commit description' })).toHaveValue(
      'Collect it in one step.',
    );
    // Not among the unpushed commits: it's been pushed.
    expect(screen.getByRole('note')).toHaveTextContent(/already pushed/);
    await fireEvent.click(screen.getByRole('checkbox', { name: 'Amend' }));
    expect(summary).toHaveValue('Half-written');
    expect(screen.queryByText(/already pushed/)).toBeNull();

    repo.unpushed = [{ oid: 'c0ffee'.padEnd(40, '0') } as never];
    await fireEvent.click(screen.getByRole('checkbox', { name: 'Amend' }));
    await vi.waitFor(() => expect(summary).toHaveValue('Add address step'));
    expect(screen.queryByText(/already pushed/)).toBeNull();
    const go = screen.getByRole('button', { name: /Amend with 2 files/ });
    await fireEvent.click(go);
    expect(amend).toHaveBeenCalledWith(
      'Add address step\n\nCollect it in one step.',
      null,
      false,
      true,
    );
  });

  it('a hook that stops an amend can be skipped with Amend anyway', async () => {
    const { repo } = setup();
    repo.unpushed = [{ oid: 'c0ffee'.padEnd(40, '0') } as never];
    const amend = vi.spyOn(repo, 'amend').mockResolvedValue(false);
    await fireEvent.click(screen.getByRole('checkbox', { name: 'Amend' }));
    await vi.waitFor(() =>
      expect(screen.getByRole('textbox', { name: 'Commit summary' })).toHaveValue(
        'Add address step',
      ),
    );
    repo.hookFailure = {
      hook: 'commit-msg',
      message: 'The commit-msg hook stopped it.',
      output: 'subject must be lower-case',
    };
    await tick();
    const box = screen.getByRole('alert');
    expect(box).toHaveTextContent('The last commit was left as it was.');
    await fireEvent.click(
      within(box).getByRole('button', { name: /Amend anyway, skipping hooks/ }),
    );
    expect(amend).toHaveBeenLastCalledWith(
      'Add address step\n\nCollect it in one step.',
      null,
      true,
      false,
    );
  });

  it('an empty box starts from commit.template; left as it is, it cannot be committed', async () => {
    vi.mocked(gitCommands.commitTemplate).mockResolvedValueOnce('feat: \n\nTicket:');
    const { summary, commit } = setup();
    await vi.waitFor(() => expect(summary).toHaveValue('feat: '));
    const desc = screen.getByRole('textbox', { name: 'Commit description' });
    expect(desc).toHaveValue('Ticket:');
    const button = screen.getByRole('button', { name: /Commit 2 files/ });
    expect(button).toBeDisabled();
    expect(button).toHaveAttribute('title', 'Fill in the commit template first');
    await fireEvent.input(summary, { target: { value: 'feat: address step' } });
    expect(button).toBeEnabled();
    await fireEvent.click(button);
    expect(commit).toHaveBeenCalledWith('feat: address step\n\nTicket:', false, null, true);
  });

  it('Conventional Commits: the type and scope pickers write the summary', async () => {
    __resetPreferencesStore();
    usePreferences().current = { ...usePreferences().current, conventionalCommits: true };
    const { summary } = setup();
    await fireEvent.input(summary, { target: { value: 'Add address step' } });
    await fireEvent.click(screen.getByRole('combobox', { name: 'Commit type' }));
    await fireEvent.mouseDown(screen.getByRole('option', { name: /^feat:/ }));
    expect(summary).toHaveValue('feat: Add address step');
    await fireEvent.input(screen.getByRole('textbox', { name: 'Commit scope' }), {
      target: { value: 'checkout' },
    });
    expect(summary).toHaveValue('feat(checkout): Add address step');
    __resetPreferencesStore();
  });

  it('the type row shows itself when a summary is already conventional', async () => {
    const { summary } = setup();
    expect(screen.queryByRole('combobox', { name: 'Commit type' })).toBeNull();
    await fireEvent.input(summary, { target: { value: 'fix(api): crash' } });
    expect(screen.getByRole('combobox', { name: 'Commit type' })).toHaveTextContent('fix');
    expect(screen.getByRole('textbox', { name: 'Commit scope' })).toHaveValue('api');
  });
});

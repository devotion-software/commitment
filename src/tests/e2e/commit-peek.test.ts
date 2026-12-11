/**
 * A local commit on the Changes page, in the right panel: its message, its
 * files (the first open, with its diff), Show in History; Esc closes it (the
 * title bar's details button shows and hides it).
 */
import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import type { FileDiff } from '$lib/types';
import CommitPeek from '$lib/components/changes/CommitPeek.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';

const diff: FileDiff = {
  path: 'src/a.ts',
  oldPath: null,
  status: 'modified',
  binary: false,
  hunks: [
    {
      header: '@@ -1 +1 @@',
      oldStart: 1,
      oldLines: 1,
      newStart: 1,
      newLines: 1,
      lines: [
        {
          kind: 'addition',
          oldLineno: null,
          newLineno: 1,
          content: 'const x = 1;\n',
          staged: false,
        },
      ],
    },
  ],
};

function setup() {
  const repo = new RepoStore('/repo');
  const peek = vi.spyOn(repo.history, 'peekCommit').mockImplementation(async (oid) => {
    repo.history.changesCommit = oid;
    repo.history.selectedCommit = oid;
    repo.history.commitDetail = {
      info: {
        oid,
        shortOid: oid.slice(0, 7),
        summary: 'Validate postcode format',
        body: 'Rejects blanks.',
        author: 'Priya',
        authorEmail: 'p@example.com',
        timestamp: 1_700_000_000,
        parents: [],
      },
      files: [
        { path: 'src/a.ts', oldPath: null, status: 'modified', additions: 1, deletions: 0 },
        { path: 'src/b.ts', oldPath: null, status: 'new', additions: 3, deletions: 0 },
      ],
      signature: null,
    } as never;
  });
  const load = vi.spyOn(repo.history, 'loadCommitFileDiff').mockImplementation(async (file) => {
    repo.history.commitFileDiffs = {
      ...repo.history.commitFileDiffs,
      [file]: { ...diff, path: file },
    };
  });
  const setView = vi.spyOn(repo, 'setView').mockResolvedValue();
  vi.spyOn(repo.history, 'selectCommit').mockResolvedValue();
  const onClose = vi.fn();
  render(CommitPeek, { props: { repo, oid: 'a41c9e2aaaa', onClose } });
  return { repo, peek, load, setView, onClose };
}

describe('CommitPeek', () => {
  it('shows the commit, its files, and the first file’s diff', async () => {
    const { peek, load } = setup();
    expect(peek).toHaveBeenCalledWith('a41c9e2aaaa');
    expect(await screen.findByText('Validate postcode format')).toBeInTheDocument();
    expect(screen.getByText('Rejects blanks.')).toBeInTheDocument();
    expect(screen.getByText('2 files changed')).toBeInTheDocument();
    await waitFor(() => expect(load).toHaveBeenCalledWith('src/a.ts'));
    await waitFor(() =>
      expect(
        Array.from(document.querySelectorAll('td.line')).some(
          (td) => td.textContent === 'const x = 1;',
        ),
      ).toBe(true),
    );
    expect(load).not.toHaveBeenCalledWith('src/b.ts');
    await fireEvent.click(screen.getByRole('button', { name: /b\.ts/ }));
    await waitFor(() => expect(load).toHaveBeenCalledWith('src/b.ts'));
  });

  it('Show in History; no Close button (the title bar toggles the panel)', async () => {
    const { setView } = setup();
    await screen.findByText('Validate postcode format');
    await fireEvent.click(screen.getByRole('button', { name: /Show in History/ }));
    expect(setView).toHaveBeenCalledWith('history');
    expect(screen.queryByRole('button', { name: /^Close/ })).toBeNull();
  });

  it('works by keyboard from the commit list: ] / [ step through the files, Esc closes', async () => {
    const { load, onClose } = setup();
    await screen.findByText('Validate postcode format');
    // The Changes page's commit list, where the focus is after picking one.
    const list = document.createElement('ul');
    list.setAttribute('data-commit-list', '');
    const row = document.createElement('button');
    list.appendChild(row);
    document.body.appendChild(list);
    row.focus();
    await fireEvent.keyDown(row, { key: ']' });
    await waitFor(() => expect(load).toHaveBeenCalledWith('src/b.ts'));
    expect(screen.getByRole('button', { name: /b\.ts/ })).toHaveAttribute('aria-expanded', 'true');
    expect(screen.getByRole('button', { name: /a\.ts/ })).toHaveAttribute('aria-expanded', 'false');
    await fireEvent.keyDown(row, { key: '[' });
    await waitFor(() =>
      expect(screen.getByRole('button', { name: /a\.ts/ })).toHaveAttribute(
        'aria-expanded',
        'true',
      ),
    );
    await fireEvent.keyDown(row, { key: 'Escape' });
    expect(onClose).toHaveBeenCalled();
    list.remove();
  });

  it('opens a file in its app, or its history, and tells the page which file it is on', async () => {
    const { repo } = setup();
    const open = vi.spyOn(repo, 'openInExternalEditor').mockResolvedValue();
    const history = vi.spyOn(repo.history, 'showFileHistory').mockResolvedValue();
    await screen.findByText('Validate postcode format');
    // The first file is open: E and ⌘⇧H (from the page) act on it.
    await waitFor(() => expect(repo.history.changesCommitFile).toBe('src/a.ts'));
    await fireEvent.click(screen.getByRole('button', { name: /^Open/ }));
    expect(open).toHaveBeenCalledWith('src/a.ts');
    await fireEvent.click(screen.getByRole('button', { name: /^File history/ }));
    expect(history).toHaveBeenCalledWith('src/a.ts');
    await fireEvent.keyDown(document.body, { key: ']' });
    await waitFor(() => expect(repo.history.changesCommitFile).toBe('src/b.ts'));
  });

  it('Esc inside a file’s diff closes the panel too', async () => {
    const { onClose } = setup();
    await screen.findByText('Validate postcode format');
    await waitFor(() => expect(document.querySelector('.diff-viewer')).not.toBeNull());
    const diffEl = document.querySelector<HTMLElement>('.diff-viewer')!;
    await fireEvent.keyDown(diffEl, { key: 'Escape' });
    expect(onClose).toHaveBeenCalled();
  });
});

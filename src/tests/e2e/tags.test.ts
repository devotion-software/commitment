/**
 * Tags: the Branches view's Tags list (check out, push, delete after asking,
 * a tag's commit in the details panel) and History's New tag… dialog.
 */
import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent, within } from '@testing-library/svelte';

vi.mock('$lib/commands/git', async (orig) => ({
  ...(await orig<typeof import('$lib/commands/git')>()),
  listTags: vi.fn().mockResolvedValue([
    {
      name: 'v2.0',
      target: 'b'.repeat(40),
      annotated: true,
      message: 'Second release',
      timestamp: 1_700_000_000,
    },
    { name: 'v1.0', target: 'a'.repeat(40), annotated: false, message: null, timestamp: 1 },
  ]),
}));

import TagsSection from '$lib/components/TagsSection.svelte';
import NewTagDialog from '$lib/components/NewTagDialog.svelte';
import CommitPeek from '$lib/components/changes/CommitPeek.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';

function store() {
  const repo = new RepoStore('/repo');
  repo.remotes = [{ name: 'origin', url: 'x' }];
  return repo;
}

describe('Tags', () => {
  it('lists the tags; Enter checks one out, the menu pushes it, ⌘⌫ deletes after asking', async () => {
    const repo = store();
    const checkout = vi.spyOn(repo, 'checkoutTag').mockResolvedValue();
    const push = vi.spyOn(repo, 'pushTag').mockResolvedValue();
    const del = vi.spyOn(repo, 'deleteTag').mockResolvedValue();
    render(TagsSection, { props: { repo } });
    const list = await screen.findByRole('listbox', { name: 'Tags' });
    const rows = within(list).getAllByRole('option');
    expect(rows[0]).toHaveTextContent('v2.0');
    expect(rows[0]).toHaveTextContent('Second release');
    await fireEvent.keyDown(rows[0], { key: 'Enter' });
    expect(checkout).toHaveBeenCalledWith('v2.0');

    await fireEvent.contextMenu(rows[1].closest('li')!);
    await fireEvent.click(screen.getByRole('menuitem', { name: /Push to origin/ }));
    expect(push).toHaveBeenCalledWith('v1.0');

    await fireEvent.keyDown(rows[1], { key: 'Backspace', metaKey: true });
    expect(del).not.toHaveBeenCalled();
    await fireEvent.click(
      within(screen.getByRole('dialog')).getByRole('button', { name: 'Delete' }),
    );
    expect(del).toHaveBeenCalledWith('v1.0');
  });

  it('clicking or arrowing to a tag shows its commit; the shown tag is marked', async () => {
    const repo = store();
    const onselect = vi.fn();
    const { rerender } = render(TagsSection, { props: { repo, onselect } });
    const list = await screen.findByRole('listbox', { name: 'Tags' });
    const rows = within(list).getAllByRole('option');
    await fireEvent.click(rows[0]);
    expect(onselect).toHaveBeenLastCalledWith(expect.objectContaining({ name: 'v2.0' }));
    await fireEvent.keyDown(rows[0], { key: 'ArrowDown' });
    expect(onselect).toHaveBeenLastCalledWith(expect.objectContaining({ name: 'v1.0' }));

    await rerender({ repo, onselect, selected: 'v1.0' });
    expect(rows[1].closest('li')).toHaveClass('shown');
    expect(rows[0].closest('li')).not.toHaveClass('shown');
  });

  it("a tag's commit panel names the tag, shows its message, and leaves the Changes page alone", async () => {
    const repo = store();
    const oid = 'b'.repeat(40);
    const peek = vi.spyOn(repo.history, 'peekCommit');
    const select = vi.spyOn(repo.history, 'selectCommit').mockImplementation(async (o) => {
      repo.history.selectedCommit = o;
      repo.history.commitDetail = {
        info: {
          oid: o,
          shortOid: o.slice(0, 7),
          summary: 'Bump version',
          body: '',
          author: 'Priya',
          authorEmail: 'p@example.com',
          timestamp: 1_700_000_000,
          parents: [],
        },
        files: [],
        signature: null,
      } as never;
    });
    render(CommitPeek, {
      props: {
        repo,
        oid,
        kicker: 'Tag v2.0',
        note: 'Second release',
        standalone: true,
        onClose: vi.fn(),
      },
    });
    expect(select).toHaveBeenCalledWith(oid);
    expect(peek).not.toHaveBeenCalled();
    expect(repo.history.changesCommit).toBeNull();
    expect(await screen.findByText('Bump version')).toBeInTheDocument();
    expect(screen.getByText('Tag v2.0')).toBeInTheDocument();
    expect(screen.getByText('Second release')).toBeInTheDocument();
  });

  it('New tag makes an annotated tag with a message, and can push it', async () => {
    const repo = store();
    const create = vi.spyOn(repo, 'createTag').mockResolvedValue();
    const push = vi.spyOn(repo, 'pushTag').mockResolvedValue();
    render(NewTagDialog, { props: { repo, commit: { oid: 'c'.repeat(40), summary: 'Ship it' } } });
    const dialog = screen.getByRole('dialog', { name: 'New tag' });
    const create_ = within(dialog).getByRole('button', { name: 'Create tag' });
    expect(create_).toBeDisabled();
    await fireEvent.input(within(dialog).getByRole('textbox', { name: 'Tag name' }), {
      target: { value: 'v3.0' },
    });
    await fireEvent.input(within(dialog).getByRole('textbox', { name: 'Tag message' }), {
      target: { value: 'Third' },
    });
    await fireEvent.click(within(dialog).getByRole('checkbox'));
    await fireEvent.click(create_);
    await vi.waitFor(() => expect(push).toHaveBeenCalledWith('v3.0'));
    expect(create).toHaveBeenCalledWith('v3.0', 'c'.repeat(40), 'Third');
  });
});

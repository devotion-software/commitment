/**
 * Dialogs take the keyboard: focus moves in, Enter presses the main button,
 * Esc cancels, Tab stays inside, and the page behind hears none of it.
 */
import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';
import DeleteBranchesDialog from '$lib/components/DeleteBranchesDialog.svelte';
import type { BranchStats } from '$lib/types';

function setup(props: Record<string, unknown> = {}) {
  // Something on the page had focus and listens for keys.
  const page = document.createElement('button');
  page.textContent = 'row';
  document.body.appendChild(page);
  page.focus();
  const pageKeys = vi.fn();
  window.addEventListener('keydown', pageKeys);
  const onconfirm = vi.fn();
  const oncancel = vi.fn();
  render(ConfirmDialog, {
    props: {
      title: 'Delete it?',
      message: 'Gone for good.',
      danger: true,
      onconfirm,
      oncancel,
      ...props,
    },
  });
  const cleanup = () => {
    window.removeEventListener('keydown', pageKeys);
    page.remove();
  };
  return { onconfirm, oncancel, pageKeys, cleanup };
}

describe('Modal keyboard', () => {
  it('moves focus to the main button; Enter confirms once and the page hears nothing', async () => {
    const { onconfirm, oncancel, pageKeys, cleanup } = setup({
      confirmText: 'Save',
      danger: false,
    });
    const confirm = screen.getByRole('button', { name: 'Save' });
    await waitFor(() => expect(document.activeElement).toBe(confirm));
    // Enter on the dialog (not on a button, whose own click would fire).
    await fireEvent.keyDown(screen.getByText('Gone for good.'), { key: 'Enter' });
    expect(onconfirm).toHaveBeenCalledTimes(1);
    expect(oncancel).not.toHaveBeenCalled();
    expect(pageKeys).not.toHaveBeenCalled();
    cleanup();
  });

  it('Esc cancels', async () => {
    const { onconfirm, oncancel, pageKeys, cleanup } = setup();
    await fireEvent.keyDown(screen.getByText('Gone for good.'), { key: 'Escape' });
    expect(oncancel).toHaveBeenCalledTimes(1);
    expect(onconfirm).not.toHaveBeenCalled();
    expect(pageKeys).not.toHaveBeenCalled();
    cleanup();
  });

  it('Tab wraps around inside the dialog', async () => {
    const { cleanup } = setup({ confirmText: 'Save', danger: false });
    const confirm = screen.getByRole('button', { name: 'Save' });
    const cancel = screen.getByRole('button', { name: 'Cancel' });
    await waitFor(() => expect(document.activeElement).toBe(confirm));
    await fireEvent.keyDown(confirm, { key: 'Tab' });
    expect(document.activeElement).toBe(cancel);
    await fireEvent.keyDown(cancel, { key: 'Tab', shiftKey: true });
    expect(document.activeElement).toBe(confirm);
    cleanup();
  });

  it("Enter doesn't confirm until the typed confirmation matches", async () => {
    const { onconfirm, cleanup } = setup({ requireTypedText: 'web' });
    const input = screen.getByPlaceholderText('web');
    await fireEvent.keyDown(input, { key: 'Enter' });
    expect(onconfirm).not.toHaveBeenCalled();
    await fireEvent.input(input, { target: { value: 'web' } });
    await fireEvent.keyDown(input, { key: 'Enter' });
    expect(onconfirm).toHaveBeenCalledTimes(1);
    cleanup();
  });

  it('Enter presses the main button even with the focus on Cancel, as Return does on a Mac', async () => {
    const { onconfirm, oncancel, cleanup } = setup({ confirmText: 'Save', danger: false });
    const cancel = screen.getByRole('button', { name: /Cancel/ });
    cancel.focus();
    const ev = new KeyboardEvent('keydown', { key: 'Enter', bubbles: true, cancelable: true });
    cancel.dispatchEvent(ev);
    expect(ev.defaultPrevented).toBe(true); // so the focused button's own click doesn't fire
    expect(onconfirm).toHaveBeenCalledTimes(1);
    expect(oncancel).not.toHaveBeenCalled();
    cleanup();
  });

  it('shows ↵ on the main button and esc on the cancel button', async () => {
    const { cleanup } = setup({ confirmText: 'Save', danger: false });
    await waitFor(() =>
      expect(screen.getByRole('button', { name: /Save/ })).toHaveAttribute('data-modal-key', '↵'),
    );
    expect(screen.getByRole('button', { name: /Cancel/ })).toHaveAttribute('data-modal-key', 'esc');
    cleanup();
  });

  it('a danger dialog starts on Cancel: plain Return never confirms, ⌘⏎ does', async () => {
    const { onconfirm, oncancel, pageKeys, cleanup } = setup({ confirmText: 'Delete' });
    const del = screen.getByRole('button', { name: /Delete/ });
    const cancel = screen.getByRole('button', { name: /Cancel/ });
    await waitFor(() => expect(document.activeElement).toBe(cancel));
    await waitFor(() => expect(del).toHaveAttribute('data-modal-key', '⌘↵'));
    expect(cancel).toHaveAttribute('data-modal-key', 'esc');
    // Return on the dialog's text, or on the Delete button itself: nothing.
    await fireEvent.keyDown(screen.getByText('Gone for good.'), { key: 'Enter' });
    del.focus();
    const onDelete = new KeyboardEvent('keydown', {
      key: 'Enter',
      bubbles: true,
      cancelable: true,
    });
    del.dispatchEvent(onDelete);
    expect(onDelete.defaultPrevented).toBe(true); // so the button's own click doesn't fire
    expect(onconfirm).not.toHaveBeenCalled();
    // Return on Cancel is left to Cancel (its own click cancels).
    cancel.focus();
    const onCancel = new KeyboardEvent('keydown', {
      key: 'Enter',
      bubbles: true,
      cancelable: true,
    });
    cancel.dispatchEvent(onCancel);
    expect(onCancel.defaultPrevented).toBe(false);
    expect(onconfirm).not.toHaveBeenCalled();
    // ⌘⏎ confirms, from anywhere.
    await fireEvent.keyDown(cancel, { key: 'Enter', metaKey: true });
    expect(onconfirm).toHaveBeenCalledTimes(1);
    expect(oncancel).not.toHaveBeenCalled();
    expect(pageKeys).not.toHaveBeenCalled();
    cleanup();
  });

  it('the delete-branch dialog is a danger one: Cancel first, ⌘⏎ deletes', async () => {
    const ondelete = vi.fn();
    const oncancel = vi.fn();
    render(DeleteBranchesDialog, {
      props: {
        branches: [{ name: 'feature/x', upstream: null } as unknown as BranchStats],
        forge: 'GitHub',
        ondelete,
        oncancel,
      },
    });
    const del = screen.getByRole('button', { name: /^Delete/ });
    const cancel = screen.getByRole('button', { name: /Cancel/ });
    await waitFor(() => expect(document.activeElement).toBe(cancel));
    await fireEvent.keyDown(del, { key: 'Enter' });
    expect(ondelete).not.toHaveBeenCalled();
    await fireEvent.keyDown(cancel, { key: 'Enter', metaKey: true });
    expect(ondelete).toHaveBeenCalledWith([{ local: 'feature/x', remote: undefined }]);
    expect(oncancel).not.toHaveBeenCalled();
    expect(del.getAttribute('data-modal-key')).toBe('⌘↵');
  });
});

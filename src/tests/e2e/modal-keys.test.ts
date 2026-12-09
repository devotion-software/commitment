/**
 * Dialogs take the keyboard: focus moves in, Enter presses the main button,
 * Esc cancels, Tab stays inside, and the page behind hears none of it.
 */
import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import ConfirmDialog from '$lib/components/ui/ConfirmDialog.svelte';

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
    const { onconfirm, oncancel, pageKeys, cleanup } = setup({ confirmText: 'Delete' });
    const confirm = screen.getByRole('button', { name: 'Delete' });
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
    const { cleanup } = setup({ confirmText: 'Delete' });
    const confirm = screen.getByRole('button', { name: 'Delete' });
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
});

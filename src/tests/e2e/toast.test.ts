/** Toasts: an error's copy button turns into a tick once the copy worked. */
import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import Toast from '$lib/components/ui/Toast.svelte';
import { useToast } from '$lib/stores/toast.svelte';

describe('Toast copy button', () => {
  it('shows a tick once the message is copied', async () => {
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    render(Toast);
    useToast().addToast('Git error: something broke', 'error');
    const btn = await screen.findByRole('button', { name: 'Copy error message' });
    await fireEvent.click(btn);
    expect(writeText).toHaveBeenCalledWith('Git error: something broke');
    await waitFor(() => expect(screen.getByRole('button', { name: 'Copied' })).toBeInTheDocument());
  });

  it('stays a copy button when copying fails', async () => {
    const writeText = vi.fn().mockRejectedValue(new Error('denied'));
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    render(Toast);
    useToast().addToast('Another error', 'error');
    const btns = await screen.findAllByRole('button', { name: 'Copy error message' });
    await fireEvent.click(btns.at(-1)!);
    await Promise.resolve();
    expect(screen.queryAllByRole('button', { name: 'Copied' })).toHaveLength(0);
  });
});

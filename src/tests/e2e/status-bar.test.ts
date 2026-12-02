/**
 * Errors from repository actions pop up as toasts (not a bar at the foot of
 * the view); the strip there is only for conflicts.
 */
import { describe, it, expect } from 'vitest';
import { render } from '@testing-library/svelte';
import { tick } from 'svelte';
import StatusBar from '$lib/components/StatusBar.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';
import { useToast } from '$lib/stores/toast.svelte';

describe('StatusBar', () => {
  it('shows each new error as an error toast, with no bar', async () => {
    const toast = useToast();
    for (const t of toast.toasts) toast.dismiss(t.id);
    const repo = new RepoStore('/repo');
    const { container } = render(StatusBar, { props: { repo } });
    repo.error = 'Push rejected';
    await tick();
    expect(toast.toasts.map((t) => [t.type, t.message])).toEqual([['error', 'Push rejected']]);
    expect(container.querySelector('.status-bar')).toBeNull();
    // The same error again, after the next action cleared it, shows again.
    repo.error = null;
    await tick();
    repo.error = 'Push rejected';
    await tick();
    expect(toast.toasts).toHaveLength(2);
  });
});

/**
 * Errors from repository actions pop up as toasts (not a bar at the foot of
 * the view) that stay until dismissed, with the step that fixes them; the
 * strip there is only for conflicts.
 */
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render } from '@testing-library/svelte';
import { tick } from 'svelte';
import StatusBar from '$lib/components/StatusBar.svelte';
import { RepoStore } from '$lib/stores/repo.svelte';
import { useToast } from '$lib/stores/toast.svelte';

const toast = useToast();

describe('StatusBar', () => {
  beforeEach(() => {
    for (const t of toast.toasts) toast.dismiss(t.id);
  });

  it('shows each failure as an error toast that stays, with no bar', async () => {
    const repo = new RepoStore('/repo');
    const { container } = render(StatusBar, { props: { repo } });
    repo.fail({ code: 'REFUSED', message: 'Push rejected', detail: null });
    await tick();
    expect(toast.toasts.map((t) => [t.type, t.message, t.duration])).toEqual([
      ['error', 'Push rejected', 0],
    ]);
    expect(container.querySelector('.status-bar')).toBeNull();
    // The same error again shows again (replacing the copy already up).
    toast.dismiss(toast.toasts[0].id);
    repo.fail({ code: 'REFUSED', message: 'Push rejected', detail: null });
    await tick();
    expect(toast.toasts).toHaveLength(1);
    repo.fail({ code: 'REFUSED', message: 'Push rejected', detail: null });
    await tick();
    expect(toast.toasts).toHaveLength(1);
  });

  it('a pre-push hook that says no offers Push anyway, skipping hooks', async () => {
    const repo = new RepoStore('/repo');
    render(StatusBar, { props: { repo } });
    const push = vi.spyOn(repo, 'push').mockResolvedValue();
    const hookErr = {
      code: 'HOOK_FAILED',
      message: 'The pre-push hook stopped it.',
      detail: 'tests failed',
    };
    repo.fail(
      hookErr,
      () => repo.push('origin'),
      () => repo.push('origin', false, false),
    );
    await tick();
    const t = toast.toasts.at(-1)!;
    expect(t.message).toBe('The pre-push hook stopped it.\ntests failed');
    expect(t.action?.label).toBe('Push anyway, skipping hooks');
    t.action?.onClick();
    expect(push).toHaveBeenCalledWith('origin', false, false);

    // A commit hook's failure shows in the commit box instead: no button here.
    repo.fail({ ...hookErr, message: 'The pre-commit hook stopped it.' });
    await tick();
    expect(toast.toasts.at(-1)?.action).toBeUndefined();
  });

  it('offers the fix: Link account, Pull first, Try again', async () => {
    const repo = new RepoStore('/repo');
    const onManageAccounts = vi.fn();
    render(StatusBar, { props: { repo, onManageAccounts } });

    repo.fail({ code: 'NO_ACCOUNT', message: 'no linked account', detail: null });
    await tick();
    expect(toast.toasts.at(-1)?.action?.label).toBe('Link account…');
    toast.toasts.at(-1)?.action?.onClick();
    expect(onManageAccounts).toHaveBeenCalled();

    const pull = vi.spyOn(repo, 'pull').mockResolvedValue('upToDate');
    repo.fail({
      code: 'GIT_ERROR',
      message: 'cannot push non-fastforwardable reference',
      detail: null,
    });
    await tick();
    expect(toast.toasts.at(-1)?.message).toMatch(/Pull first/);
    toast.toasts.at(-1)?.action?.onClick();
    expect(pull).toHaveBeenCalled();

    const retry = vi.fn();
    repo.fail({ code: 'NETWORK_ERROR', message: 'offline', detail: null }, retry);
    await tick();
    expect(toast.toasts.at(-1)?.action?.label).toBe('Try again');
    toast.toasts.at(-1)?.action?.onClick();
    expect(retry).toHaveBeenCalled();
  });
});

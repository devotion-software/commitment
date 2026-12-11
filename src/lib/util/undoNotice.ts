/**
 * Undo on the notice after a destructive action (deleting a branch or a
 * stash, a merge, a rebase, Undo commit): the notice's button puts things
 * back as they were.
 */
import type { useToast } from '$lib/stores/toast.svelte';
import type { RepoStore } from '$lib/stores/repo.svelte';

type Toasts = ReturnType<typeof useToast>;

/** How long a notice with Undo stays up: long enough to reach for it. */
export const UNDO_MS = 8000;

/** A notice's Undo button that runs `fn` and says `done` once it has. */
export function undoAction(toast: Toasts, fn: () => Promise<void>, done: string) {
  return {
    label: 'Undo',
    onClick: () =>
      void fn().then(
        () => toast.addToast(done, 'success', 2500),
        () => {
          // Shown by the store.
        },
      ),
  };
}

/** After Undo commit: say so, with Undo to make the commit again. */
export async function undoLastCommitWithNotice(
  toast: Toasts,
  repo: RepoStore,
  summary: string | undefined,
): Promise<void> {
  const undone = await repo.undoLastCommit();
  if (!undone) return;
  toast.addToast(
    `Undid “${summary}”: its changes are back, staged.`,
    'success',
    UNDO_MS,
    undoAction(toast, () => repo.redoCommit(undone.oid, undone.message), `“${summary}” is back.`),
  );
}

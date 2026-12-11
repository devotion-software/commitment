import { undoAction, UNDO_MS } from '$lib/util/undoNotice';
import type { RepoStore } from '$lib/stores/repo.svelte';
import type { useToast } from '$lib/stores/toast.svelte';
import { useKeybindings } from '$lib/stores/keybindings.svelte';
import { displayChord } from '$lib/keybindings/keymap';

/**
 * Say a rebase finished. If the branch was already pushed, its remote copy
 * still has the old commits, so a plain push would be refused: say so and
 * offer Force push (which asks to confirm first).
 */
export function rebasedToast(
  toast: ReturnType<typeof useToast>,
  repo: RepoStore,
  message: string,
  /** Where the branch was before, for Undo (null when it can't be offered). */
  before: string | null = null,
): void {
  if (repo.needsForcePush) {
    const chord = useKeybindings().chordFor('force-push');
    const upstream = repo.status?.upstream;
    toast.addToast(
      `${message} ${upstream} still has the old commits: force push to replace them${
        chord ? ` (${displayChord(chord)})` : ''
      }.`,
      'success',
      12000,
      { label: 'Force push', onClick: () => repo.requestForcePush() },
    );
  } else if (before) {
    toast.addToast(
      message,
      'success',
      UNDO_MS,
      undoAction(toast, () => repo.undoTo(before), 'The branch is back as it was.'),
    );
  } else {
    toast.addToast(message, 'success', 3500);
  }
}

/**
 * Whether an app shortcut should be held back because a dialog, the command
 * palette or a menu is open: its keys are its own, not the app's behind it
 * (⌘⌥S mustn't stash behind a Confirm, ⌘0 mustn't check out main behind
 * Settings). Only the palette's own toggle gets through.
 */

/** Commands that still run while an overlay is open. */
export const OVERLAY_SAFE: ReadonlySet<string> = new Set(['command-palette']);

/** An overlay is open: a modal (palettes and dialogs), a context menu or a picker. */
export function overlayOpen(doc: Document = document): boolean {
  return !!doc.querySelector('[aria-modal="true"], .ctx-menu, .picker');
}

export function heldByOverlay(commandId: string, doc: Document = document): boolean {
  return overlayOpen(doc) && !OVERLAY_SAFE.has(commandId);
}

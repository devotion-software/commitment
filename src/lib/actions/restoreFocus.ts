/**
 * Svelte action for overlays (dialogs, menus, popovers): remembers what had
 * focus when the overlay appeared and hands focus back to it when the overlay
 * goes away — so closing a dialog or a menu never leaves the keyboard
 * stranded on <body>. If that element has since disappeared (e.g. the file
 * you discarded), the workspace's own recovery picks a sensible place instead.
 */
export function restoreFocus(_node: HTMLElement) {
  const previous = document.activeElement as HTMLElement | null;
  return {
    destroy() {
      // After the overlay has gone (and any focus it set has been dropped).
      requestAnimationFrame(() => {
        const active = document.activeElement;
        const stranded = !active || active === document.body;
        if (stranded && previous && previous.isConnected && previous !== document.body) {
          previous.focus({ preventScroll: true });
        }
      });
    },
  };
}

/**
 * Tracks whether the user is driving the app with the keyboard or the pointer,
 * as `data-input="keyboard" | "pointer"` on <html>. Keyboard-only affordances
 * (the active-panel outline) key off it, so mouse users never see them and
 * keyboard users always do — regardless of how focus got where it is.
 */
export function trackInputMode(root: HTMLElement = document.documentElement): () => void {
  const set = (mode: 'keyboard' | 'pointer') => {
    if (root.dataset.input !== mode) root.dataset.input = mode;
  };
  const onKey = (e: KeyboardEvent) => {
    // Modifier presses alone (e.g. holding ⌘ before a click) don't count.
    if (['Meta', 'Control', 'Alt', 'Shift'].includes(e.key)) return;
    set('keyboard');
  };
  const onPointer = () => set('pointer');
  set('pointer');
  window.addEventListener('keydown', onKey, true);
  window.addEventListener('pointerdown', onPointer, true);
  return () => {
    window.removeEventListener('keydown', onKey, true);
    window.removeEventListener('pointerdown', onPointer, true);
  };
}

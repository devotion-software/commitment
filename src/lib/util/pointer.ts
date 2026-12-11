/**
 * The end of a pointer drag. `pointerup` alone isn't enough: a cancelled
 * pointer (pointercancel) or a release outside the window (which the page
 * never hears; it shows as the window losing focus) would leave the drag on,
 * and each new press would add another listener.
 */

/** Call `up` when the pointer is released, or `cancel` when the drag is cut
 *  short; whichever comes first, once. Returns a function that stops
 *  listening (call it before starting another drag). */
export function onDragEnd(up: () => void, cancel: () => void): () => void {
  const stop = () => {
    window.removeEventListener('pointerup', onUp);
    window.removeEventListener('pointercancel', onCancel);
    window.removeEventListener('blur', onCancel);
  };
  const onUp = () => {
    stop();
    up();
  };
  const onCancel = () => {
    stop();
    cancel();
  };
  window.addEventListener('pointerup', onUp);
  window.addEventListener('pointercancel', onCancel);
  window.addEventListener('blur', onCancel);
  return stop;
}

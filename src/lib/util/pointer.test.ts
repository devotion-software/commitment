import { describe, it, expect, vi } from 'vitest';
import { onDragEnd } from './pointer';

describe('onDragEnd', () => {
  it('ends once on release, or cancels on pointercancel or losing focus', () => {
    const up = vi.fn();
    const cancel = vi.fn();
    onDragEnd(up, cancel);
    window.dispatchEvent(new Event('pointerup'));
    window.dispatchEvent(new Event('pointerup'));
    expect(up).toHaveBeenCalledTimes(1);
    expect(cancel).not.toHaveBeenCalled();

    onDragEnd(up, cancel);
    window.dispatchEvent(new Event('pointercancel'));
    window.dispatchEvent(new Event('blur'));
    expect(cancel).toHaveBeenCalledTimes(1);

    const stop = onDragEnd(up, cancel);
    stop();
    window.dispatchEvent(new Event('pointerup'));
    expect(up).toHaveBeenCalledTimes(1);
  });
});

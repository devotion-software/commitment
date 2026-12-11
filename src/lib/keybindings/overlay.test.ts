import { describe, it, expect, afterEach } from 'vitest';
import { heldByOverlay, overlayOpen } from './overlay';

describe('heldByOverlay', () => {
  afterEach(() => {
    document.body.innerHTML = '';
  });

  it('lets every shortcut through when nothing is open', () => {
    expect(overlayOpen()).toBe(false);
    expect(heldByOverlay('stash-all')).toBe(false);
  });

  it.each([
    ['a confirm dialog', '<div role="dialog" aria-modal="true"></div>'],
    ['a context menu', '<div class="ctx-menu"></div>'],
    ['a picker', '<div class="picker"></div>'],
  ])('holds app shortcuts behind %s, but not the palette toggle', (_, html) => {
    document.body.innerHTML = html;
    expect(heldByOverlay('stash-all')).toBe(true);
    expect(heldByOverlay('checkout-main')).toBe(true);
    expect(heldByOverlay('command-palette')).toBe(false);
  });
});

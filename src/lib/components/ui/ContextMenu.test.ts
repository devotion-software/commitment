import { describe, it, expect, vi, afterEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import { createRawSnippet } from 'svelte';
import ContextMenu from './ContextMenu.svelte';

const items = createRawSnippet(() => ({
  render: () =>
    `<div><button role="menuitem">Copy</button><button role="menuitem" disabled>Paste</button><button role="menuitem">Delete</button></div>`,
}));

function setup(props: Record<string, unknown> = {}) {
  const onclose = vi.fn();
  const r = render(ContextMenu, {
    props: { x: 100, y: 120, open: true, onclose, children: items, ...props },
  });
  const menu = () => screen.getByRole('menu');
  return { ...r, onclose, menu };
}

const item = (name: string) => screen.getByRole('menuitem', { name });

describe('ContextMenu', () => {
  afterEach(() => {
    vi.restoreAllMocks();
  });

  it('renders nothing while closed', () => {
    setup({ open: false });
    expect(screen.queryByRole('menu')).toBeNull();
  });

  it('opens at the pointer with its size and stacking options', () => {
    const { menu } = setup({ minWidth: 200, zIndex: 900, class: 'mine' });
    expect(menu().style.left).toBe('100px');
    expect(menu().style.top).toBe('120px');
    expect(menu().style.minWidth).toBe('200px');
    expect(menu().style.zIndex).toBe('900');
    expect(menu()).toHaveClass('ctx-menu', 'mine');
  });

  it('opened with the pointer, focuses the menu itself, highlighting nothing', async () => {
    document.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true }));
    const { menu } = setup();
    await waitFor(() => expect(document.activeElement).toBe(menu()));
  });

  it('opened from the keyboard, focuses the first item', async () => {
    document.dispatchEvent(new KeyboardEvent('keydown', { key: 'F10', bubbles: true }));
    setup();
    await waitFor(() => expect(document.activeElement).toBe(item('Copy')));
  });

  it('arrows move between enabled items and wrap', async () => {
    document.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true }));
    const { menu } = setup();
    await waitFor(() => expect(document.activeElement).toBe(menu()));
    // From nothing, ArrowUp goes to the last item.
    await fireEvent.keyDown(document, { key: 'ArrowUp' });
    expect(document.activeElement).toBe(item('Delete'));
    // The disabled Paste is skipped.
    await fireEvent.keyDown(document, { key: 'ArrowUp' });
    expect(document.activeElement).toBe(item('Copy'));
    await fireEvent.keyDown(document, { key: 'ArrowUp' });
    expect(document.activeElement).toBe(item('Delete'));
    await fireEvent.keyDown(document, { key: 'ArrowDown' });
    expect(document.activeElement).toBe(item('Copy'));
    await fireEvent.keyDown(document, { key: 'ArrowDown' });
    expect(document.activeElement).toBe(item('Delete'));
  });

  it('ArrowDown from nothing goes to the first item', async () => {
    document.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true }));
    const { menu } = setup();
    await waitFor(() => expect(document.activeElement).toBe(menu()));
    await fireEvent.keyDown(document, { key: 'ArrowDown' });
    expect(document.activeElement).toBe(item('Copy'));
  });

  it('Escape closes it', async () => {
    const { onclose } = setup();
    await fireEvent.keyDown(document, { key: 'Escape' });
    expect(onclose).toHaveBeenCalledTimes(1);
  });

  it('a mousedown outside closes it; inside it or on a submenu does not', async () => {
    const { onclose } = setup();
    await fireEvent.mouseDown(item('Copy'));
    const sub = document.createElement('div');
    sub.setAttribute('data-ctx-submenu', '');
    const inner = document.createElement('span');
    sub.appendChild(inner);
    document.body.appendChild(sub);
    await fireEvent.mouseDown(inner);
    expect(onclose).not.toHaveBeenCalled();
    await fireEvent.mouseDown(document.body);
    expect(onclose).toHaveBeenCalledTimes(1);
    sub.remove();
  });

  it('a mousedown inside does not steal focus', async () => {
    const { menu } = setup();
    // fireEvent returns false when the default was prevented.
    expect(await fireEvent.mouseDown(menu())).toBe(false);
  });

  it('is pushed back on screen near the edges, growing from the nearest corner', async () => {
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockReturnValue({
      width: 200,
      height: 300,
    } as DOMRect);
    const { menu } = setup({ x: window.innerWidth - 50, y: window.innerHeight - 20 });
    await waitFor(() => expect(menu().style.left).toBe(`${window.innerWidth - 208}px`));
    expect(menu().style.top).toBe(`${window.innerHeight - 308}px`);
    expect(menu().style.transformOrigin).toBe('bottom right');
    expect(menu().style.maxHeight).toBe('');
  });

  it('a menu taller than the window is pinned to the top and scrolls', async () => {
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockReturnValue({
      width: 100,
      height: window.innerHeight + 100,
    } as DOMRect);
    const { menu } = setup({ x: 10, y: 300 });
    await waitFor(() => expect(menu().style.maxHeight).toBe(`${window.innerHeight - 16}px`));
    expect(menu().style.top).toBe('8px');
    expect(menu().style.left).toBe('10px');
    expect(menu().style.transformOrigin).toBe('bottom left');
  });
});

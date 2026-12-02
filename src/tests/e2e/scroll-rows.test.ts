/**
 * ScrollRows: a card's list is capped at ten rows and scrolls, with a fade and
 * a "N more" pill while there's more below.
 */
import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';
import { createRawSnippet } from 'svelte';
import ScrollRows from '$lib/components/changes/ScrollRows.svelte';

const rows = createRawSnippet(() => ({
  render: () =>
    `<ul>${Array.from({ length: 15 }, (_, i) => `<li data-nav-index="${i}">row ${i}</li>`).join('')}</ul>`,
}));

/** jsdom has no layout: give the scroller the sizes a browser would. */
function fakeLayout(el: HTMLElement, scrollTop: number) {
  Object.defineProperty(el, 'scrollHeight', { configurable: true, value: 15 * 35 });
  Object.defineProperty(el, 'clientHeight', { configurable: true, value: 10 * 35 });
  el.querySelectorAll<HTMLElement>('[data-nav-index]').forEach((r) =>
    Object.defineProperty(r, 'offsetHeight', { configurable: true, value: 35 }),
  );
  el.scrollTop = scrollTop;
}

describe('ScrollRows', () => {
  it('caps the list at ten rows', () => {
    const { container } = render(ScrollRows, { props: { noun: 'file', children: rows } });
    const scroller = container.querySelector<HTMLElement>('.scroller')!;
    expect(scroller.getAttribute('style')).toContain('--max-rows: 10');
    expect(screen.getByText('row 14')).toBeInTheDocument();
  });

  it('says how many more rows are below, and stops once scrolled to the end', async () => {
    const { container } = render(ScrollRows, { props: { noun: 'file', children: rows } });
    const scroller = container.querySelector<HTMLElement>('.scroller')!;
    fakeLayout(scroller, 0);
    await fireEvent.scroll(scroller);
    // Scrolling is measured once per frame.
    await vi.waitFor(() =>
      expect(screen.getByRole('button', { name: /5 more files/ })).toBeInTheDocument(),
    );
    expect(container.querySelector('.wrap')).toHaveClass('fade-bottom');

    fakeLayout(scroller, 5 * 35);
    await fireEvent.scroll(scroller);
    await vi.waitFor(() => expect(screen.queryByRole('button', { name: /more files/ })).toBeNull());
    expect(container.querySelector('.wrap')).toHaveClass('fade-top');
  });
});

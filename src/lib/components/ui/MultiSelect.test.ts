import { describe, it, expect, vi, beforeAll } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import MultiSelect from './MultiSelect.svelte';

const OPTIONS = [
  { value: 'alice', label: 'Alice' },
  { value: 'bob', label: 'Bob', color: '#f00' },
  { value: 'carol', label: 'Carol' },
];

function setup(props: Record<string, unknown> = {}) {
  const onchange = vi.fn();
  const r = render(MultiSelect, {
    props: { options: OPTIONS, 'aria-label': 'Authors', onchange, ...props },
  });
  const trigger = screen.getByRole('combobox', { name: 'Authors' });
  return { ...r, onchange, trigger };
}

// jsdom has no layout, so no scrollIntoView.
beforeAll(() => {
  Element.prototype.scrollIntoView ??= vi.fn();
});

const options = () => screen.queryAllByRole('option');
const focused = () => options().find((o) => o.getAttribute('data-focused') === 'true');

describe('MultiSelect', () => {
  it('shows the placeholder, one label, or a count on the trigger', async () => {
    const { trigger, rerender } = setup({ placeholder: 'Anyone' });
    expect(trigger).toHaveTextContent('Anyone');
    expect(trigger).toHaveClass('select-trigger--placeholder');
    await rerender({ values: ['bob'] });
    expect(trigger).toHaveTextContent('Bob');
    expect(trigger).not.toHaveClass('select-trigger--placeholder');
    await rerender({ values: ['bob', 'carol'] });
    expect(trigger).toHaveTextContent('2 selected');
    // A value no option has falls back to the placeholder.
    await rerender({ values: ['zed'] });
    expect(trigger).toHaveTextContent('Anyone');
  });

  it('opens on click, marks the selected options, and closes on a second click', async () => {
    const { trigger } = setup({ values: ['bob'] });
    expect(options()).toHaveLength(0);
    await fireEvent.click(trigger);
    expect(trigger).toHaveAttribute('aria-expanded', 'true');
    const listbox = screen.getByRole('listbox', { name: 'Authors' });
    expect(listbox).toHaveAttribute('aria-multiselectable', 'true');
    expect(options().map((o) => o.getAttribute('aria-selected'))).toEqual([
      'false',
      'true',
      'false',
    ]);
    // The first option is highlighted; Bob's colour dot is drawn.
    expect(focused()).toHaveTextContent('Alice');
    expect(listbox.querySelectorAll('.option-dot')).toHaveLength(1);
    await fireEvent.click(trigger);
    expect(options()).toHaveLength(0);
    expect(trigger).toHaveAttribute('aria-expanded', 'false');
  });

  it('toggles options with the mouse and stays open', async () => {
    const { trigger, onchange } = setup();
    await fireEvent.click(trigger);
    await fireEvent.mouseDown(options()[0]);
    expect(onchange).toHaveBeenLastCalledWith(['alice']);
    await fireEvent.mouseDown(options()[2]);
    expect(onchange).toHaveBeenLastCalledWith(['alice', 'carol']);
    expect(trigger).toHaveTextContent('2 selected');
    // Toggling one again removes it.
    await fireEvent.mouseDown(options()[0]);
    expect(onchange).toHaveBeenLastCalledWith(['carol']);
    expect(options()).toHaveLength(3);
  });

  it('hovering an option highlights it', async () => {
    const { trigger } = setup();
    await fireEvent.click(trigger);
    await fireEvent.mouseEnter(options()[2]);
    expect(focused()).toHaveTextContent('Carol');
    expect(options()[2]).toHaveClass('option--focused');
  });

  it('Clear selection empties the values', async () => {
    const { trigger, onchange } = setup({ values: ['alice', 'bob'] });
    await fireEvent.click(trigger);
    await fireEvent.click(screen.getByRole('button', { name: 'Clear selection' }));
    expect(onchange).toHaveBeenLastCalledWith([]);
    expect(trigger).toHaveTextContent('All');
    expect(screen.queryByRole('button', { name: 'Clear selection' })).toBeNull();
  });

  it('opens from the keyboard on the trigger and moves the highlight with arrows', async () => {
    const { trigger } = setup();
    await fireEvent.keyDown(trigger, { key: 'ArrowDown' });
    expect(focused()).toHaveTextContent('Alice');
    await fireEvent.keyDown(trigger, { key: 'ArrowDown' });
    expect(focused()).toHaveTextContent('Bob');
    await fireEvent.keyDown(trigger, { key: 'ArrowUp' });
    await fireEvent.keyDown(trigger, { key: 'ArrowUp' });
    // Wraps to the end.
    expect(focused()).toHaveTextContent('Carol');
    await fireEvent.keyDown(trigger, { key: 'Escape' });
    expect(options()).toHaveLength(0);
  });

  it('Enter and Space on the trigger open it too', async () => {
    const { trigger } = setup();
    await fireEvent.keyDown(trigger, { key: 'Enter' });
    expect(options()).toHaveLength(3);
    await fireEvent.keyDown(trigger, { key: 'Escape' });
    await fireEvent.keyDown(trigger, { key: ' ' });
    expect(options()).toHaveLength(3);
  });

  it('in the list, arrows wrap, Enter/Space toggle the highlighted option, Escape closes', async () => {
    const { trigger, onchange } = setup();
    await fireEvent.click(trigger);
    const listbox = screen.getByRole('listbox');
    await fireEvent.keyDown(listbox, { key: 'ArrowUp' });
    expect(focused()).toHaveTextContent('Carol');
    await fireEvent.keyDown(listbox, { key: 'ArrowDown' });
    expect(focused()).toHaveTextContent('Alice');
    await fireEvent.keyDown(listbox, { key: 'ArrowDown' });
    await fireEvent.keyDown(listbox, { key: 'Enter' });
    expect(onchange).toHaveBeenLastCalledWith(['bob']);
    await fireEvent.keyDown(listbox, { key: ' ' });
    expect(onchange).toHaveBeenLastCalledWith([]);
    await fireEvent.keyDown(listbox, { key: 'Escape' });
    expect(options()).toHaveLength(0);
    expect(document.activeElement).toBe(trigger);
  });

  it('Tab in the list closes it', async () => {
    const { trigger } = setup();
    await fireEvent.click(trigger);
    await fireEvent.keyDown(screen.getByRole('listbox'), { key: 'Tab' });
    expect(options()).toHaveLength(0);
  });

  it('a mousedown outside closes it; one inside does not', async () => {
    const { trigger } = setup();
    await fireEvent.click(trigger);
    await fireEvent.mouseDown(screen.getByRole('listbox'));
    expect(options()).toHaveLength(3);
    await fireEvent.mouseDown(document.body);
    expect(options()).toHaveLength(0);
  });

  it('does nothing when disabled', async () => {
    const { trigger } = setup({ disabled: true });
    expect(trigger).toBeDisabled();
    expect(trigger).toHaveClass('select-trigger--disabled');
    // A disabled button gets no click; the keyboard path is guarded too.
    await fireEvent.keyDown(trigger, { key: 'Enter' });
    expect(options()).toHaveLength(0);
  });

  describe('searchable', () => {
    async function openSearch(props: Record<string, unknown> = {}) {
      const s = setup({ searchable: true, ...props });
      await fireEvent.click(s.trigger);
      const search = screen.getByPlaceholderText('Search…');
      return { ...s, search };
    }

    it('focuses the search field and filters the options', async () => {
      const { search } = await openSearch();
      await waitFor(() => expect(document.activeElement).toBe(search));
      await fireEvent.input(search, { target: { value: 'car' } });
      expect(options().map((o) => o.textContent?.trim())).toEqual(['Carol']);
      expect(focused()).toHaveTextContent('Carol');
    });

    it('says No results when nothing matches, and Enter does nothing', async () => {
      const { search, onchange } = await openSearch();
      await fireEvent.input(search, { target: { value: 'zzz' } });
      expect(options()).toHaveLength(0);
      expect(screen.getByText('No results')).toBeInTheDocument();
      await fireEvent.keyDown(search, { key: 'ArrowDown' });
      await fireEvent.keyDown(search, { key: 'ArrowUp' });
      await fireEvent.keyDown(search, { key: 'Enter' });
      expect(onchange).not.toHaveBeenCalled();
    });

    it('arrows move and Enter toggles from the search field', async () => {
      const { search, onchange } = await openSearch();
      await fireEvent.keyDown(search, { key: 'ArrowDown' });
      expect(focused()).toHaveTextContent('Bob');
      await fireEvent.keyDown(search, { key: 'ArrowUp' });
      await fireEvent.keyDown(search, { key: 'ArrowUp' });
      expect(focused()).toHaveTextContent('Carol');
      await fireEvent.keyDown(search, { key: 'Enter' });
      expect(onchange).toHaveBeenLastCalledWith(['carol']);
      // Still open after toggling.
      expect(options()).toHaveLength(3);
    });

    it('Escape from the search field closes and clears the query', async () => {
      const { search, trigger } = await openSearch();
      await fireEvent.input(search, { target: { value: 'bo' } });
      await fireEvent.keyDown(search, { key: 'Escape' });
      expect(options()).toHaveLength(0);
      await fireEvent.click(trigger);
      expect(screen.getByPlaceholderText('Search…')).toHaveValue('');
      expect(options()).toHaveLength(3);
    });

    it('Tab from the search field closes', async () => {
      const { search } = await openSearch();
      await fireEvent.keyDown(search, { key: 'Tab' });
      expect(options()).toHaveLength(0);
    });
  });
});

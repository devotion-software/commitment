import { describe, it, expect, vi, beforeAll } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/svelte';
import Select from './Select.svelte';

beforeAll(() => {
  Element.prototype.scrollIntoView ??= vi.fn();
});

const FLAT = [
  { value: 'asc', label: 'Oldest first' },
  { value: 'desc', label: 'Newest first' },
  { value: 'name', label: 'By name' },
];

const GROUPED = [
  {
    group: 'Local',
    options: [
      { value: 'main', label: 'main' },
      { value: 'dev', label: 'dev' },
    ],
  },
  { group: 'Remote', options: [{ value: 'origin/main', label: 'origin/main' }] },
];

function setup(props: Record<string, unknown> = {}) {
  const onchange = vi.fn();
  const r = render(Select, {
    props: { options: FLAT, 'aria-label': 'Sort', onchange, ...props },
  });
  const trigger = screen.getByRole('combobox', { name: 'Sort' });
  return { ...r, onchange, trigger };
}

const options = () => screen.queryAllByRole('option');
const labels = () => options().map((o) => o.textContent?.trim());
const focused = () => options().find((o) => o.getAttribute('data-focused') === 'true');

describe('Select', () => {
  it('shows the selected label, or the placeholder', async () => {
    const { trigger, rerender } = setup({ placeholder: 'Choose…' });
    expect(trigger).toHaveTextContent('Choose…');
    expect(trigger.querySelector('.trigger-label--placeholder')).not.toBeNull();
    await rerender({ value: 'desc' });
    expect(trigger).toHaveTextContent('Newest first');
    expect(trigger.querySelector('.trigger-label--placeholder')).toBeNull();
  });

  it('opens on the selected option and picks with the mouse', async () => {
    const { trigger, onchange } = setup({ value: 'desc' });
    await fireEvent.click(trigger);
    expect(focused()).toHaveTextContent('Newest first');
    expect(screen.getByRole('option', { name: 'Newest first' })).toHaveAttribute(
      'aria-selected',
      'true',
    );
    await fireEvent.mouseEnter(options()[2]);
    expect(focused()).toHaveTextContent('By name');
    await fireEvent.mouseDown(options()[2]);
    expect(onchange).toHaveBeenCalledWith('name');
    expect(options()).toHaveLength(0);
    expect(trigger).toHaveTextContent('By name');
    expect(document.activeElement).toBe(trigger);
  });

  it('trigger keys: open, move with wrap-around, Escape closes', async () => {
    const { trigger } = setup();
    await fireEvent.keyDown(trigger, { key: 'ArrowUp' });
    expect(focused()).toHaveTextContent('Oldest first');
    await fireEvent.keyDown(trigger, { key: 'ArrowUp' });
    expect(focused()).toHaveTextContent('By name');
    await fireEvent.keyDown(trigger, { key: 'ArrowDown' });
    expect(focused()).toHaveTextContent('Oldest first');
    await fireEvent.keyDown(trigger, { key: 'Escape' });
    expect(options()).toHaveLength(0);
    // A second click closes too.
    await fireEvent.click(trigger);
    await fireEvent.click(trigger);
    expect(options()).toHaveLength(0);
  });

  it('list keys: arrows wrap, Enter / Space pick, Tab and Escape close', async () => {
    const { trigger, onchange } = setup();
    await fireEvent.click(trigger);
    const list = screen.getByRole('listbox');
    await fireEvent.keyDown(list, { key: 'ArrowUp' });
    expect(focused()).toHaveTextContent('By name');
    await fireEvent.keyDown(list, { key: 'ArrowDown' });
    await fireEvent.keyDown(list, { key: 'ArrowDown' });
    await fireEvent.keyDown(list, { key: 'Enter' });
    expect(onchange).toHaveBeenLastCalledWith('desc');

    await fireEvent.click(trigger);
    await fireEvent.keyDown(screen.getByRole('listbox'), { key: ' ' });
    expect(onchange).toHaveBeenLastCalledWith('desc');

    await fireEvent.click(trigger);
    await fireEvent.keyDown(screen.getByRole('listbox'), { key: 'Tab' });
    expect(options()).toHaveLength(0);
    await fireEvent.click(trigger);
    await fireEvent.keyDown(screen.getByRole('listbox'), { key: 'Escape' });
    expect(options()).toHaveLength(0);
  });

  it('closes on a mousedown outside, not inside', async () => {
    const { trigger } = setup();
    await fireEvent.click(trigger);
    await fireEvent.mouseDown(screen.getByRole('listbox'));
    expect(options()).toHaveLength(3);
    await fireEvent.mouseDown(document.body);
    expect(options()).toHaveLength(0);
  });

  it('does not open when disabled', async () => {
    const { trigger } = setup({ disabled: true });
    expect(trigger).toBeDisabled();
    await fireEvent.keyDown(trigger, { key: 'Enter' });
    expect(options()).toHaveLength(0);
  });

  it('shows group headings and picks from them', async () => {
    const { trigger, onchange } = setup({ options: GROUPED, value: 'origin/main' });
    expect(trigger).toHaveTextContent('origin/main');
    await fireEvent.click(trigger);
    expect(screen.getByText('Local')).toHaveClass('option-group-label');
    expect(screen.getByText('Remote')).toBeInTheDocument();
    expect(focused()).toHaveTextContent('origin/main');
    await fireEvent.mouseEnter(options()[1]);
    expect(focused()).toHaveTextContent('dev');
    await fireEvent.mouseDown(options()[1]);
    expect(onchange).toHaveBeenCalledWith('dev');
  });

  describe('searchable', () => {
    async function openSearch(props: Record<string, unknown> = {}) {
      const s = setup({ searchable: true, ...props });
      await fireEvent.click(s.trigger);
      const search = screen.getByPlaceholderText('Search…');
      return { ...s, search };
    }

    it('focuses the search and filters fuzzily, highlighting an exact match', async () => {
      const { search } = await openSearch();
      await waitFor(() => expect(document.activeElement).toBe(search));
      await fireEvent.input(search, { target: { value: 'nwf' } });
      expect(labels()).toEqual(['Newest first']);
      await fireEvent.input(search, { target: { value: 'first' } });
      expect(labels()).toEqual(['Oldest first', 'Newest first']);
      await fireEvent.input(search, { target: { value: 'newest first' } });
      expect(focused()).toHaveTextContent('Newest first');
    });

    it('matches by substring when fuzzy is off', async () => {
      const { search } = await openSearch({ fuzzy: false });
      await fireEvent.input(search, { target: { value: 'nwf' } });
      expect(labels()).toEqual([]);
      expect(screen.getByText('No results')).toBeInTheDocument();
      await fireEvent.input(search, { target: { value: 'NAME' } });
      expect(labels()).toEqual(['By name']);
    });

    it('filters within groups and drops empty ones', async () => {
      const { search } = await openSearch({ options: GROUPED });
      await fireEvent.input(search, { target: { value: 'origin' } });
      expect(labels()).toEqual(['origin/main']);
      expect(screen.queryByText('Local')).toBeNull();
      expect(screen.getByText('Remote')).toBeInTheDocument();
    });

    it('arrows and Enter work from the search field', async () => {
      const { search, onchange } = await openSearch();
      await fireEvent.keyDown(search, { key: 'ArrowDown' });
      expect(focused()).toHaveTextContent('Newest first');
      await fireEvent.keyDown(search, { key: 'ArrowUp' });
      await fireEvent.keyDown(search, { key: 'ArrowUp' });
      expect(focused()).toHaveTextContent('By name');
      await fireEvent.keyDown(search, { key: 'Enter' });
      expect(onchange).toHaveBeenCalledWith('name');
      expect(options()).toHaveLength(0);
    });

    it('with no matches, arrows and Enter do nothing', async () => {
      const { search, onchange } = await openSearch();
      await fireEvent.input(search, { target: { value: 'zzz' } });
      await fireEvent.keyDown(search, { key: 'ArrowDown' });
      await fireEvent.keyDown(search, { key: 'ArrowUp' });
      await fireEvent.keyDown(search, { key: 'Enter' });
      expect(onchange).not.toHaveBeenCalled();
      expect(screen.getByText('No results')).toBeInTheDocument();
    });

    it('Escape and Tab from the search field close and clear it', async () => {
      const { search, trigger } = await openSearch();
      await fireEvent.input(search, { target: { value: 'by' } });
      await fireEvent.keyDown(search, { key: 'Escape' });
      expect(options()).toHaveLength(0);
      await fireEvent.click(trigger);
      expect(screen.getByPlaceholderText('Search…')).toHaveValue('');
      await fireEvent.keyDown(screen.getByPlaceholderText('Search…'), { key: 'Tab' });
      expect(options()).toHaveLength(0);
    });
  });
});

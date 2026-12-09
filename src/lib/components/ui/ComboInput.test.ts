import { describe, it, expect, vi, beforeAll } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';
import { tick } from 'svelte';
import ComboInput from './ComboInput.svelte';

const SUGGESTIONS = ['main', 'develop', 'feature/login'];

// jsdom has no layout, so no scrollIntoView.
beforeAll(() => {
  Element.prototype.scrollIntoView ??= vi.fn();
});

function setup(props: Record<string, unknown> = {}) {
  const onchange = vi.fn();
  const r = render(ComboInput, {
    props: { suggestions: SUGGESTIONS, placeholder: 'Branch', onchange, ...props },
  });
  const input = screen.getByRole('combobox') as HTMLInputElement;
  return { ...r, onchange, input };
}

const options = () => screen.queryAllByRole('option');
const labels = () => options().map((o) => o.textContent?.trim());
const focused = () => options().find((o) => o.getAttribute('data-focused') === 'true');
const chevron = (c: HTMLElement) => c.querySelector('.combo-chevron') as HTMLElement;

describe('ComboInput', () => {
  it('opens the suggestions on focus with none highlighted', async () => {
    const { input } = setup();
    expect(input).toHaveAttribute('placeholder', 'Branch');
    expect(options()).toHaveLength(0);
    await fireEvent.focus(input);
    expect(input).toHaveAttribute('aria-expanded', 'true');
    expect(labels()).toEqual(SUGGESTIONS);
    expect(focused()).toBeUndefined();
  });

  it('typing filters the suggestions and reports free text', async () => {
    const { input, onchange } = setup();
    await fireEvent.input(input, { target: { value: 'feat' } });
    expect(onchange).toHaveBeenLastCalledWith('feat');
    expect(labels()).toEqual(['feature/login']);
    // Text matching nothing hides the list but keeps the value.
    await fireEvent.input(input, { target: { value: 'hotfix/x' } });
    expect(onchange).toHaveBeenLastCalledWith('hotfix/x');
    expect(screen.queryByRole('listbox')).toBeNull();
    expect(input).toHaveAttribute('aria-expanded', 'true');
  });

  it('marks the suggestion equal to the current value', async () => {
    const { input } = setup({ value: 'develop' });
    expect(input.value).toBe('develop');
    await fireEvent.focus(input);
    expect(screen.getByRole('option', { name: 'develop' })).toHaveAttribute(
      'aria-selected',
      'true',
    );
  });

  it('arrows move the highlight (clamped) and Enter picks it', async () => {
    const { input, onchange } = setup();
    input.focus();
    await tick();
    await fireEvent.keyDown(input, { key: 'Escape' });
    expect(options()).toHaveLength(0);
    // ArrowDown while closed just opens.
    await fireEvent.keyDown(input, { key: 'ArrowDown' });
    expect(labels()).toEqual(SUGGESTIONS);
    expect(focused()).toBeUndefined();
    await fireEvent.keyDown(input, { key: 'ArrowDown' });
    await fireEvent.keyDown(input, { key: 'ArrowDown' });
    await fireEvent.keyDown(input, { key: 'ArrowDown' });
    await fireEvent.keyDown(input, { key: 'ArrowDown' });
    expect(focused()).toHaveTextContent('feature/login');
    await fireEvent.keyDown(input, { key: 'ArrowUp' });
    expect(focused()).toHaveTextContent('develop');
    await fireEvent.keyDown(input, { key: 'Enter' });
    expect(onchange).toHaveBeenLastCalledWith('develop');
    expect(input.value).toBe('develop');
    expect(options()).toHaveLength(0);
  });

  it('ArrowUp past the first returns to no highlight, and Enter then does nothing', async () => {
    const { input, onchange } = setup();
    await fireEvent.focus(input);
    await fireEvent.keyDown(input, { key: 'ArrowDown' });
    await fireEvent.keyDown(input, { key: 'ArrowUp' });
    await fireEvent.keyDown(input, { key: 'ArrowUp' });
    expect(focused()).toBeUndefined();
    await fireEvent.keyDown(input, { key: 'Enter' });
    expect(onchange).not.toHaveBeenCalled();
    expect(options()).toHaveLength(3);
  });

  it('a mousedown on a suggestion picks it; hovering highlights it', async () => {
    const { input, onchange } = setup();
    input.focus();
    await tick();
    await fireEvent.mouseEnter(options()[2]);
    expect(focused()).toHaveTextContent('feature/login');
    await fireEvent.mouseDown(options()[0]);
    expect(onchange).toHaveBeenLastCalledWith('main');
    expect(input.value).toBe('main');
    expect(options()).toHaveLength(0);
  });

  it('Escape and Tab close the list', async () => {
    const { input } = setup();
    await fireEvent.focus(input);
    await fireEvent.keyDown(input, { key: 'Escape' });
    expect(options()).toHaveLength(0);
    await fireEvent.keyDown(input, { key: 'ArrowDown' });
    expect(options()).toHaveLength(3);
    await fireEvent.keyDown(input, { key: 'Tab' });
    expect(options()).toHaveLength(0);
  });

  it('a mousedown outside closes it; one on the list does not', async () => {
    const { input } = setup();
    await fireEvent.focus(input);
    await fireEvent.mouseDown(screen.getByRole('listbox'));
    expect(options()).toHaveLength(3);
    await fireEvent.mouseDown(document.body);
    expect(options()).toHaveLength(0);
  });

  it('the chevron opens the list and focuses the input', async () => {
    const { container, input } = setup();
    await fireEvent.mouseDown(chevron(container));
    expect(options()).toHaveLength(3);
    expect(document.activeElement).toBe(input);
    expect(chevron(container)).toHaveClass('combo-chevron--open');
  });

  it('the chevron closes the list when it is open', async () => {
    const { container, input } = setup();
    await fireEvent.mouseDown(chevron(container));
    expect(options()).toHaveLength(3);
    await fireEvent.mouseDown(chevron(container));
    expect(options()).toHaveLength(0);
    expect(chevron(container)).not.toHaveClass('combo-chevron--open');
    expect(document.activeElement).toBe(input);
  });

  it('stays closed when disabled', async () => {
    const { input, container } = setup({ disabled: true });
    expect(input).toBeDisabled();
    await fireEvent.focus(input);
    await fireEvent.mouseDown(chevron(container));
    expect(options()).toHaveLength(0);
  });
});

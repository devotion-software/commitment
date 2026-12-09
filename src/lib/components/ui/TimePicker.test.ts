import { describe, it, expect, vi } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';
import TimePicker from './TimePicker.svelte';

function setup(value = '09:05:30') {
  const onchange = vi.fn();
  const r = render(TimePicker, { props: { value, onchange } });
  const h = screen.getByRole('textbox', { name: 'Hours' }) as HTMLInputElement;
  const m = screen.getByRole('textbox', { name: 'Minutes' }) as HTMLInputElement;
  const s = screen.getByRole('textbox', { name: 'Seconds' }) as HTMLInputElement;
  return { ...r, onchange, h, m, s };
}

describe('TimePicker', () => {
  it('shows the value padded in three fields', () => {
    const { h, m, s } = setup('7:05');
    expect([h.value, m.value, s.value]).toEqual(['07', '05', '00']);
  });

  it('treats an unparseable value as midnight', () => {
    const { h, m, s } = setup('soon');
    expect([h.value, m.value, s.value]).toEqual(['00', '00', '00']);
  });

  it('follows a new value from outside', async () => {
    const { h, m, s, rerender } = setup();
    await rerender({ value: '23:59:58' });
    expect([h.value, m.value, s.value]).toEqual(['23', '59', '58']);
  });

  it('the arrow buttons step each field and wrap', async () => {
    const { onchange } = setup('23:59:00');
    await fireEvent.click(screen.getByRole('button', { name: 'Increment hours' }));
    expect(onchange).toHaveBeenLastCalledWith('00:59:00');
    await fireEvent.click(screen.getByRole('button', { name: 'Increment minutes' }));
    expect(onchange).toHaveBeenLastCalledWith('00:00:00');
    await fireEvent.click(screen.getByRole('button', { name: 'Decrement seconds' }));
    expect(onchange).toHaveBeenLastCalledWith('00:00:59');
    await fireEvent.click(screen.getByRole('button', { name: 'Decrement hours' }));
    expect(onchange).toHaveBeenLastCalledWith('23:00:59');
    await fireEvent.click(screen.getByRole('button', { name: 'Decrement minutes' }));
    expect(onchange).toHaveBeenLastCalledWith('23:59:59');
    await fireEvent.click(screen.getByRole('button', { name: 'Increment seconds' }));
    expect(onchange).toHaveBeenLastCalledWith('23:59:00');
  });

  it('ArrowUp / ArrowDown step the focused field', async () => {
    const { h, m, s, onchange } = setup('10:00:00');
    await fireEvent.keyDown(h, { key: 'ArrowUp' });
    expect(onchange).toHaveBeenLastCalledWith('11:00:00');
    await fireEvent.keyDown(m, { key: 'ArrowDown' });
    expect(onchange).toHaveBeenLastCalledWith('11:59:00');
    await fireEvent.keyDown(s, { key: 'ArrowUp' });
    expect(onchange).toHaveBeenLastCalledWith('11:59:01');
    await fireEvent.keyDown(h, { key: 'ArrowDown' });
    await fireEvent.keyDown(m, { key: 'ArrowUp' });
    await fireEvent.keyDown(s, { key: 'ArrowDown' });
    expect(onchange).toHaveBeenLastCalledWith('10:00:00');
    expect([h.value, m.value, s.value]).toEqual(['10', '00', '00']);
  });

  it('typing two digits commits the field and moves to the next', async () => {
    const { h, m, s, onchange } = setup('00:00:00');
    h.focus();
    await fireEvent.input(h, { target: { value: '14' } });
    expect(onchange).toHaveBeenLastCalledWith('14:00:00');
    expect(document.activeElement).toBe(m);
    const calls = onchange.mock.calls.length;
    await fireEvent.input(m, { target: { value: '3' } });
    // One digit waits for more.
    expect(onchange).toHaveBeenCalledTimes(calls);
    await fireEvent.input(m, { target: { value: '30' } });
    expect(onchange).toHaveBeenLastCalledWith('14:30:00');
    expect(document.activeElement).toBe(s);
    await fireEvent.input(s, { target: { value: '45' } });
    expect(onchange).toHaveBeenLastCalledWith('14:30:45');
  });

  it('clamps out-of-range entries and strips non-digits', async () => {
    const { h, m, s, onchange } = setup('00:00:00');
    await fireEvent.input(h, { target: { value: '99' } });
    expect(onchange).toHaveBeenLastCalledWith('23:00:00');
    expect(h.value).toBe('23');
    await fireEvent.input(m, { target: { value: '7a' } });
    expect(m.value).toBe('7');
    await fireEvent.input(s, { target: { value: '75' } });
    expect(onchange).toHaveBeenLastCalledWith('23:00:59');
  });

  it('commits and pads a partial entry on blur, and an empty one becomes 0', async () => {
    const { h, m, onchange } = setup('12:34:56');
    await fireEvent.focus(m);
    await fireEvent.input(m, { target: { value: '5' } });
    await fireEvent.blur(m);
    expect(onchange).toHaveBeenLastCalledWith('12:05:56');
    expect(m.value).toBe('05');
    await fireEvent.focus(h);
    await fireEvent.input(h, { target: { value: '' } });
    await fireEvent.blur(h);
    expect(onchange).toHaveBeenLastCalledWith('00:05:56');
    expect(h.value).toBe('00');
  });

  it('keeps the raw text in the field being typed in when the value changes', async () => {
    const { m, rerender } = setup('12:34:56');
    await fireEvent.focus(m);
    await fireEvent.input(m, { target: { value: '4' } });
    await rerender({ value: '12:40:56' });
    expect(m.value).toBe('4');
  });

  it('Tab and Shift+Tab move between the fields, committing as they go', async () => {
    const { h, m, s, onchange } = setup('01:02:03');
    await fireEvent.input(h, { target: { value: '8' } });
    await fireEvent.keyDown(h, { key: 'Tab' });
    expect(onchange).toHaveBeenLastCalledWith('08:02:03');
    expect(document.activeElement).toBe(m);
    await fireEvent.keyDown(m, { key: 'Tab' });
    expect(document.activeElement).toBe(s);
    await fireEvent.keyDown(s, { key: 'Tab', shiftKey: true });
    expect(document.activeElement).toBe(m);
    await fireEvent.keyDown(m, { key: 'Tab', shiftKey: true });
    expect(document.activeElement).toBe(h);
  });

  it('leaves Tab from seconds and Shift+Tab from hours to the browser', async () => {
    const { h, s } = setup();
    // Not cancelled: fireEvent returns false when preventDefault was called.
    expect(await fireEvent.keyDown(s, { key: 'Tab' })).toBe(true);
    expect(await fireEvent.keyDown(h, { key: 'Tab', shiftKey: true })).toBe(true);
  });

  it('Escape commits the field and leaves it', async () => {
    const { s, onchange } = setup('01:02:03');
    s.focus();
    await fireEvent.input(s, { target: { value: '9' } });
    await fireEvent.keyDown(s, { key: 'Escape' });
    expect(onchange).toHaveBeenCalledWith('01:02:09');
    expect(document.activeElement).not.toBe(s);
    expect(s.value).toBe('09');
  });

  it('selects the field text on focus', async () => {
    vi.useFakeTimers();
    try {
      const { h } = setup();
      const select = vi.spyOn(h, 'select');
      await fireEvent.focus(h);
      vi.runAllTimers();
      expect(select).toHaveBeenCalled();
    } finally {
      vi.useRealTimers();
    }
  });
});

import { describe, it, expect, vi, beforeAll } from 'vitest';
import { render, screen, fireEvent } from '@testing-library/svelte';
import DatePicker from './DatePicker.svelte';

// jsdom has no layout, so no scrollIntoView (the month/year Selects use it).
beforeAll(() => {
  Element.prototype.scrollIntoView ??= vi.fn();
});

function setup(value: string) {
  const onchange = vi.fn();
  const r = render(DatePicker, { props: { value, onchange } });
  return { ...r, onchange };
}

const days = (c: HTMLElement) => Array.from(c.querySelectorAll<HTMLButtonElement>('.dp-day'));
const current = (c: HTMLElement) => days(c).filter((d) => !d.classList.contains('dp-day--other'));
const other = (c: HTMLElement) => days(c).filter((d) => d.classList.contains('dp-day--other'));
const month = () => screen.getByRole('combobox', { name: 'Month' });
const year = () => screen.getByRole('combobox', { name: 'Year' });

describe('DatePicker', () => {
  it("opens on the value's month with six full weeks, the chosen day pressed", () => {
    const { container } = setup('2024-02-15');
    expect(month()).toHaveTextContent('February');
    expect(year()).toHaveTextContent('2024');
    expect(days(container)).toHaveLength(42);
    // February 2024 starts on a Thursday: four January days lead in.
    expect(
      other(container)
        .slice(0, 4)
        .map((d) => d.textContent?.trim()),
    ).toEqual(['28', '29', '30', '31']);
    expect(current(container)).toHaveLength(29);
    const pressed = days(container).filter((d) => d.getAttribute('aria-pressed') === 'true');
    expect(pressed).toHaveLength(1);
    expect(pressed[0]).toHaveAccessibleName('February 15, 2024');
    expect(pressed[0]).toHaveClass('dp-day--selected');
    // Only this month's days are in the tab order.
    expect(other(container).every((d) => d.tabIndex === -1)).toBe(true);
    expect(current(container).every((d) => d.tabIndex === 0)).toBe(true);
  });

  it('names greyed days by their own month and year', () => {
    const { container } = setup('2024-01-10');
    const others = other(container);
    // One December day leads in; February days trail.
    expect(others[0]).toHaveAccessibleName('December 31, 2023');
    expect(others[others.length - 1]).toHaveAccessibleName(/^February \d+, 2024$/);
  });

  it('picks a day in the month shown', async () => {
    const { container, onchange } = setup('2024-02-15');
    await fireEvent.click(current(container)[2]);
    expect(onchange).toHaveBeenCalledWith('2024-02-03');
  });

  it('picks a lead-in or trailing day from the neighbouring month, across years', async () => {
    const jan = setup('2024-01-10');
    // January 2024 starts on a Monday: one December day leads in.
    await fireEvent.click(other(jan.container)[0]);
    expect(jan.onchange).toHaveBeenCalledWith('2023-12-31');
    jan.unmount();

    const dec = setup('2023-12-05');
    const trailing = other(dec.container).filter((d) => d.textContent?.trim() === '1');
    await fireEvent.click(trailing[0]);
    expect(dec.onchange).toHaveBeenCalledWith('2024-01-01');
  });

  it('the arrows step the month and wrap the year', async () => {
    const { container } = setup('2024-01-10');
    await fireEvent.click(screen.getByRole('button', { name: 'Previous month' }));
    expect(month()).toHaveTextContent('December');
    expect(year()).toHaveTextContent('2023');
    // The chosen day isn't in this month, so nothing is pressed.
    expect(container.querySelector('.dp-day--selected')).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: 'Next month' }));
    await fireEvent.click(screen.getByRole('button', { name: 'Next month' }));
    expect(month()).toHaveTextContent('February');
    expect(year()).toHaveTextContent('2024');
  });

  it('the month and year dropdowns jump the calendar', async () => {
    const { container, onchange } = setup('2024-02-15');
    await fireEvent.click(month());
    await fireEvent.mouseDown(screen.getByRole('option', { name: 'May' }));
    expect(month()).toHaveTextContent('May');
    await fireEvent.click(year());
    const search = screen.getByPlaceholderText('Search…');
    await fireEvent.input(search, { target: { value: '2030' } });
    await fireEvent.keyDown(search, { key: 'Enter' });
    expect(year()).toHaveTextContent('2030');
    await fireEvent.click(current(container)[0]);
    expect(onchange).toHaveBeenCalledWith('2030-05-01');
  });

  it("marks today when showing the current month, and starts there when there's no value", () => {
    const { container } = setup('');
    const now = new Date();
    const today = container.querySelector('.dp-day--today');
    expect(today).toHaveTextContent(String(now.getDate()));
    expect(year()).toHaveTextContent(String(now.getFullYear()));
    expect(container.querySelector('.dp-day--selected')).toBeNull();
  });
});

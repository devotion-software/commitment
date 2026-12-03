import { describe, it, expect, vi } from 'vitest';
import { radioGroups } from './radioGroups';

function setup(checked = 1) {
  document.body.innerHTML = `
    <div id="root">
      <div role="radiogroup" aria-label="Theme">
        ${['a', 'b', 'c']
          .map(
            (id, i) =>
              `<button id="${id}" role="radio" aria-checked="${i === checked}">${id}</button>`,
          )
          .join('')}
      </div>
    </div>`;
  const root = document.getElementById('root')!;
  const clicked = vi.fn();
  root.addEventListener('click', (e) => clicked((e.target as HTMLElement).id));
  const action = radioGroups(root);
  const radio = (id: string) => document.getElementById(id) as HTMLElement;
  const press = (id: string, key: string) => {
    const e = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true });
    radio(id).dispatchEvent(e);
    return e;
  };
  return { action, radio, press, clicked };
}

describe('radioGroups', () => {
  it('makes the group one Tab stop: its checked radio', () => {
    const { radio } = setup(1);
    expect([radio('a').tabIndex, radio('b').tabIndex, radio('c').tabIndex]).toEqual([-1, 0, -1]);
  });

  it('arrows move to the next / previous radio and choose it', () => {
    const { radio, press, clicked } = setup(0);
    radio('a').focus();
    press('a', 'ArrowRight');
    expect(document.activeElement).toBe(radio('b'));
    expect(clicked).toHaveBeenLastCalledWith('b');
    press('b', 'End');
    expect(clicked).toHaveBeenLastCalledWith('c');
    press('c', 'ArrowUp');
    expect(clicked).toHaveBeenLastCalledWith('b');
  });

  it("leaves ← on the first radio to the page, and doesn't wrap at the end", () => {
    const { press, clicked } = setup(0);
    expect(press('a', 'ArrowLeft').defaultPrevented).toBe(false);
    press('c', 'ArrowRight');
    expect(clicked).toHaveBeenLastCalledWith('c');
    expect(clicked).not.toHaveBeenCalledWith('a');
  });
});

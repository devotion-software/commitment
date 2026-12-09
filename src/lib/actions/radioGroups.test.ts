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

  it('in a group that wraps, ↑/↓ move to the nearest radio in the row above / below', () => {
    document.body.innerHTML = `
      <div id="root"><div role="radiogroup" aria-label="Theme">
        ${['a', 'b', 'c', 'd', 'e'].map((id) => `<button id="${id}" role="radio" aria-checked="${id === 'a'}">${id}</button>`).join('')}
      </div></div>`;
    // a b c on the top row, d e below (d under a, e under b).
    const at: Record<string, [number, number]> = {
      a: [0, 0],
      b: [100, 0],
      c: [200, 0],
      d: [0, 60],
      e: [100, 60],
    };
    for (const [id, [left, top]] of Object.entries(at))
      document.getElementById(id)!.getBoundingClientRect = () =>
        ({ left, top, width: 90, height: 50 }) as DOMRect;
    const root = document.getElementById('root')!;
    radioGroups(root);
    const press = (id: string, key: string) => {
      const e = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true });
      document.getElementById(id)!.dispatchEvent(e);
      return e;
    };
    press('b', 'ArrowDown');
    expect(document.activeElement?.id).toBe('e');
    press('e', 'ArrowUp');
    expect(document.activeElement?.id).toBe('b');
    // From the end of a row, ↓ goes to the nearest below; ← / → still run on.
    press('c', 'ArrowDown');
    expect(document.activeElement?.id).toBe('e');
    press('c', 'ArrowRight');
    expect(document.activeElement?.id).toBe('d');
    // ↑ from the top row is left to the page.
    expect(press('a', 'ArrowUp').defaultPrevented).toBe(false);
  });
});

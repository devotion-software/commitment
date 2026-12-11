import { describe, it, expect, vi } from 'vitest';
import {
  handleListKeydown,
  isTextEntry,
  focusRegionEntry,
  moveRegionFocus,
  forwardSidebarKey,
  isForwardedKey,
  type ListNavOptions,
} from './listNav';

/** Build a minimal KeyboardEvent-like object with a spied preventDefault. */
function keyEvent(key: string): KeyboardEvent {
  return { key, preventDefault: vi.fn() } as unknown as KeyboardEvent;
}

function opts(over: Partial<ListNavOptions> = {}): ListNavOptions {
  return { count: 3, index: 0, select: vi.fn(), ...over };
}

describe('handleListKeydown', () => {
  it('leaves arrows with ⌘, Ctrl or ⌥ to the shortcut they belong to', () => {
    for (const mod of ['metaKey', 'ctrlKey', 'altKey']) {
      const select = vi.fn();
      const e = new KeyboardEvent('keydown', { key: 'ArrowDown', shiftKey: true, [mod]: true });
      expect(handleListKeydown(e, { count: 3, index: 0, select })).toBe(false);
      expect(select).not.toHaveBeenCalled();
      expect(e.defaultPrevented).toBe(false);
    }
  });

  it('moves down and up, clamped to the ends', () => {
    const select = vi.fn();
    handleListKeydown(keyEvent('ArrowDown'), opts({ index: 0, select }));
    expect(select).toHaveBeenCalledWith(1);

    select.mockClear();
    handleListKeydown(keyEvent('ArrowDown'), opts({ index: 2, count: 3, select }));
    expect(select).not.toHaveBeenCalled(); // already at the last row

    select.mockClear();
    handleListKeydown(keyEvent('ArrowUp'), opts({ index: 0, select }));
    expect(select).not.toHaveBeenCalled(); // already at the first row
  });

  it('Home and End jump to the ends', () => {
    const select = vi.fn();
    handleListKeydown(keyEvent('End'), opts({ index: 0, count: 5, select }));
    expect(select).toHaveBeenCalledWith(4);

    select.mockClear();
    handleListKeydown(keyEvent('Home'), opts({ index: 4, count: 5, select }));
    expect(select).toHaveBeenCalledWith(0);
  });

  it('selects the first row when nothing is selected yet', () => {
    const select = vi.fn();
    handleListKeydown(keyEvent('ArrowDown'), opts({ index: -1, select }));
    expect(select).toHaveBeenCalledWith(0);
  });

  it('runs toggle on Space and activate on Enter for the current row', () => {
    const toggle = vi.fn();
    const activate = vi.fn();
    handleListKeydown(keyEvent(' '), opts({ index: 1, toggle }));
    expect(toggle).toHaveBeenCalledWith(1);

    handleListKeydown(keyEvent('Enter'), opts({ index: 2, activate }));
    expect(activate).toHaveBeenCalledWith(2);
  });

  it('ignores Space/Enter when no handler is provided or nothing is selected', () => {
    expect(handleListKeydown(keyEvent(' '), opts({ index: 1 }))).toBe(false);
    expect(handleListKeydown(keyEvent('Enter'), opts({ index: 1 }))).toBe(false);
    expect(handleListKeydown(keyEvent(' '), opts({ index: -1, toggle: vi.fn() }))).toBe(false);
  });

  it('does nothing for an empty list or unrelated keys', () => {
    const select = vi.fn();
    expect(handleListKeydown(keyEvent('ArrowDown'), opts({ count: 0, select }))).toBe(false);
    expect(handleListKeydown(keyEvent('a'), opts({ select }))).toBe(false);
    expect(select).not.toHaveBeenCalled();
  });

  it('prevents default only when it handles the event', () => {
    const handled = keyEvent('ArrowDown');
    handleListKeydown(handled, opts());
    expect(handled.preventDefault).toHaveBeenCalled();

    const ignored = keyEvent('a');
    handleListKeydown(ignored, opts());
    expect(ignored.preventDefault).not.toHaveBeenCalled();
  });
});

describe('isTextEntry', () => {
  it('detects inputs, textareas and contenteditable elements', () => {
    expect(isTextEntry(document.createElement('input'))).toBe(true);
    expect(isTextEntry(document.createElement('textarea'))).toBe(true);

    const editable = document.createElement('div');
    Object.defineProperty(editable, 'isContentEditable', { value: true });
    expect(isTextEntry(editable)).toBe(true);
  });

  it('returns false for non-text elements and null', () => {
    expect(isTextEntry(document.createElement('button'))).toBe(false);
    expect(isTextEntry(document.createElement('ul'))).toBe(false);
    expect(isTextEntry(null)).toBe(false);
  });
});

/** Build a container of three regions: a list, a diff target, and an empty one. */
function regionFixture() {
  const container = document.createElement('div');
  container.innerHTML = `
    <div data-focus-region="a">
      <button data-nav-index="0" tabindex="-1">a0</button>
      <button data-nav-index="1" tabindex="0">a1</button>
    </div>
    <div data-focus-region="b">
      <div data-focus-target tabindex="-1">diff</div>
    </div>
    <div data-focus-region="c"></div>
  `;
  document.body.appendChild(container);
  return container;
}

describe('focusRegionEntry', () => {
  it('prefers the roving-current item, then the first item', () => {
    const container = regionFixture();
    const a = container.querySelector('[data-focus-region="a"]')!;
    expect(focusRegionEntry(a)).toBe(true);
    expect(document.activeElement?.textContent).toBe('a1'); // tabindex="0" wins
    container.remove();
  });

  it('falls back to a data-focus-target when there is no list', () => {
    const container = regionFixture();
    const b = container.querySelector('[data-focus-region="b"]')!;
    expect(focusRegionEntry(b)).toBe(true);
    expect(document.activeElement?.textContent).toBe('diff');
    container.remove();
  });

  it('skips a hidden (inert) region, e.g. a hidden page', () => {
    const container = regionFixture();
    const a = container.querySelector('[data-focus-region="a"]')!;
    a.setAttribute('inert', '');
    expect(focusRegionEntry(a)).toBe(false);
    container.remove();
  });

  it('returns false for a region with nothing focusable', () => {
    const container = regionFixture();
    const c = container.querySelector('[data-focus-region="c"]')!;
    expect(focusRegionEntry(c)).toBe(false);
    container.remove();
  });
});

describe('moveRegionFocus', () => {
  it('moves right into the next region', () => {
    const container = regionFixture();
    const active = container.querySelector('[data-nav-index="1"]') as HTMLElement;
    active.focus();
    expect(moveRegionFocus(container, active, 1)).toBe(true);
    expect(document.activeElement?.textContent).toBe('diff');
    container.remove();
  });

  it('moves left back to the previous region', () => {
    const container = regionFixture();
    const active = container.querySelector('[data-focus-target]') as HTMLElement;
    active.focus();
    expect(moveRegionFocus(container, active, -1)).toBe(true);
    expect(document.activeElement?.textContent).toBe('a1');
    container.remove();
  });

  it('skips regions with no focusable entry and stops at the edges', () => {
    const container = regionFixture();
    // From the diff region, moving right skips the empty region 'c' → no move.
    const active = container.querySelector('[data-focus-target]') as HTMLElement;
    active.focus();
    expect(moveRegionFocus(container, active, 1)).toBe(false);
    expect(document.activeElement).toBe(active);
    container.remove();
  });

  it('returns false when focus is outside any region', () => {
    const container = regionFixture();
    const outside = document.createElement('button');
    document.body.appendChild(outside);
    expect(moveRegionFocus(container, outside, 1)).toBe(false);
    outside.remove();
    container.remove();
  });
});

describe('cycleRegionFocus', () => {
  it('moves to the next region and wraps from the last to the first', async () => {
    const { cycleRegionFocus } = await import('./listNav');
    const container = regionFixture();
    const diff = container.querySelector('[data-focus-target]') as HTMLElement;
    diff.focus();
    // From the diff (region b), forward skips empty c and wraps to a.
    expect(cycleRegionFocus(container, diff, 1)).toBe(true);
    expect(document.activeElement?.textContent).toBe('a1');
    // And backward from a wraps round to b.
    expect(cycleRegionFocus(container, document.activeElement, -1)).toBe(true);
    expect(document.activeElement?.textContent).toBe('diff');
    container.remove();
  });
});

describe('forwardSidebarKey', () => {
  function setup() {
    document.body.innerHTML = `
      <main>
        <nav data-focus-region="views"><button id="view">Changes</button></nav>
        <div data-focus-region="commits">
          <ul id="list">
            <li><button data-nav-index="0" tabindex="-1">one</button></li>
            <li><button id="row" data-nav-index="1" tabindex="0">two</button></li>
          </ul>
        </div>
      </main>`;
    const main = document.querySelector('main') as HTMLElement;
    const seen: KeyboardEvent[] = [];
    document.getElementById('list')!.addEventListener('keydown', (e) => {
      seen.push(e);
      if (e.key === ']') e.preventDefault();
    });
    document.getElementById('view')!.focus();
    return { main, seen };
  }
  const key = (k: string, init: KeyboardEventInit = {}) =>
    new KeyboardEvent('keydown', { key: k, cancelable: true, ...init });

  it("hands a page key to the view's selected row", () => {
    const { main, seen } = setup();
    const e = key(']');
    expect(forwardSidebarKey(e, main)).toBe(true);
    expect(e.defaultPrevented).toBe(true);
    expect(seen[0].target).toBe(document.getElementById('row'));
    expect(isForwardedKey(seen[0])).toBe(true);
  });

  it('reports a key the view ignores as unhandled, so global shortcuts still run', () => {
    const { main, seen } = setup();
    const e = key('k', { metaKey: true });
    expect(forwardSidebarKey(e, main)).toBe(false);
    expect(seen).toHaveLength(1);
    expect(e.defaultPrevented).toBe(false);
  });

  it("keeps the sidebar's own keys, and does nothing with focus elsewhere", () => {
    const { main, seen } = setup();
    expect(forwardSidebarKey(key('ArrowDown'), main)).toBe(false);
    expect(forwardSidebarKey(key('Enter'), main)).toBe(false);
    document.getElementById('row')!.focus();
    expect(forwardSidebarKey(key(']'), main)).toBe(false);
    expect(seen).toHaveLength(0);
  });
});

describe('isTextEntry', () => {
  const make = (html: string) => {
    const d = document.createElement('div');
    d.innerHTML = html;
    return d.firstElementChild!;
  };
  it('is true for typing fields, selects and editable content', () => {
    expect(isTextEntry(make('<input type="text">'))).toBe(true);
    expect(isTextEntry(make('<input>'))).toBe(true);
    expect(isTextEntry(make('<input type="search">'))).toBe(true);
    expect(isTextEntry(make('<textarea></textarea>'))).toBe(true);
    expect(isTextEntry(make('<select><option>a</option></select>'))).toBe(true);
  });
  it('is false for checkboxes, radios, buttons and plain elements', () => {
    expect(isTextEntry(make('<input type="checkbox">'))).toBe(false);
    expect(isTextEntry(make('<input type="radio">'))).toBe(false);
    expect(isTextEntry(make('<input type="range">'))).toBe(false);
    expect(isTextEntry(make('<button></button>'))).toBe(false);
    expect(isTextEntry(make('<div></div>'))).toBe(false);
    expect(isTextEntry(null)).toBe(false);
  });
});

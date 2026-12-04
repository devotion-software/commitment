import { describe, it, expect } from 'vitest';
import { render } from '@testing-library/svelte';
import Kbd from './Kbd.svelte';

describe('Kbd', () => {
  it('slashes a 0 so it reads differently from O, keeping the spoken label', () => {
    const { container } = render(Kbd, { props: { chord: 'Mod+0' } });
    const zeros = container.querySelectorAll('.zero');
    expect(zeros).toHaveLength(1);
    expect(zeros[0].textContent).toBe('0');
    expect(container.querySelector('.kbd')?.getAttribute('aria-label')).toMatch(/0/);
  });

  it('slashes it in a single keycap too, and leaves other keys alone', () => {
    const one = render(Kbd, { props: { chord: 'Mod+0', single: true } });
    expect(one.container.querySelectorAll('.zero')).toHaveLength(1);
    const o = render(Kbd, { props: { chord: 'Mod+o' } });
    expect(o.container.querySelectorAll('.zero')).toHaveLength(0);
  });

  it('lowers the return arrow so it sits centred', () => {
    const { container } = render(Kbd, { props: { chord: 'Mod+Enter', single: true } });
    expect(container.querySelector('.enter')?.textContent).toBe('↵');
  });
});

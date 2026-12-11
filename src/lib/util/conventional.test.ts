import { describe, it, expect } from 'vitest';
import { parseConventional, formatConventional, withPart } from './conventional';

describe('conventional commits', () => {
  it('reads type, scope, breaking and subject', () => {
    expect(parseConventional('feat(ui)!: new box')).toEqual({
      type: 'feat',
      scope: 'ui',
      breaking: true,
      subject: 'new box',
    });
    expect(parseConventional('fix: crash')).toEqual({
      type: 'fix',
      scope: '',
      breaking: false,
      subject: 'crash',
    });
    expect(parseConventional('Fix the crash')).toBeNull();
    expect(parseConventional('Area: description')).toBeNull();
  });

  it('writes them back', () => {
    expect(
      formatConventional({ type: 'docs', scope: ' api ', breaking: false, subject: 'x' }),
    ).toBe('docs(api): x');
    expect(formatConventional({ type: '', scope: 'a', breaking: true, subject: 'x' })).toBe('x');
  });

  it('changes one part, keeping the rest', () => {
    expect(withPart('Fix the crash', { type: 'fix' })).toBe('fix: Fix the crash');
    expect(withPart('fix: crash', { scope: 'core' })).toBe('fix(core): crash');
    expect(withPart('fix(core): crash', { type: 'perf' })).toBe('perf(core): crash');
    expect(withPart('fix(core): crash', { type: '' })).toBe('crash');
  });
});

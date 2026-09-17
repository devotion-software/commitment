import { describe, it, expect } from 'vitest';
import { languageForPath, highlightLine } from './highlight';

describe('languageForPath', () => {
  it('maps common extensions', () => {
    expect(languageForPath('src/main.rs')).toBe('rust');
    expect(languageForPath('a/b/App.tsx')).toBe('typescript');
    expect(languageForPath('style.css')).toBe('css');
    expect(languageForPath('data.json')).toBe('json');
    expect(languageForPath('Cargo.toml')).toBe('ini');
  });

  it('is case-insensitive on the extension', () => {
    expect(languageForPath('README.MD')).toBe('markdown');
  });

  it('returns null for unknown or extensionless files', () => {
    expect(languageForPath('Makefile')).toBeNull();
    expect(languageForPath('data.weirdext')).toBeNull();
  });
});

describe('highlightLine', () => {
  it('escapes HTML when no language is given', () => {
    const out = highlightLine('a < b && c > d', null);
    expect(out).toContain('&lt;');
    expect(out).toContain('&gt;');
    expect(out).toContain('&amp;');
    expect(out).not.toContain('<b');
  });

  it('produces highlighted markup for a known language', () => {
    const out = highlightLine('const x = 1;', 'javascript');
    // hljs wraps tokens in spans; at minimum the text survives and is escaped.
    expect(out).toContain('const');
    expect(out).toContain('hljs');
  });

  it('falls back to escaped text for an unregistered language', () => {
    const out = highlightLine('x < y', 'brainfuck');
    expect(out).toContain('&lt;');
  });
});

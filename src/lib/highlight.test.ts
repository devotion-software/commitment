import { describe, it, expect } from 'vitest';
import { languageForPath, highlightLine, highlightBlock } from './highlight';

describe('languageForPath', () => {
  it('maps common extensions', () => {
    expect(languageForPath('src/main.rs')).toBe('rust');
    expect(languageForPath('a/b/App.tsx')).toBe('typescript');
    expect(languageForPath('style.css')).toBe('css');
    expect(languageForPath('data.json')).toBe('json');
    expect(languageForPath('Cargo.toml')).toBe('ini');
  });

  it('knows PHP, Ruby, Swift and friends, and files known by name', () => {
    expect(languageForPath('database/migrations/2026_12_07_add_url.php')).toBe('php');
    expect(languageForPath('app/models/user.rb')).toBe('ruby');
    expect(languageForPath('Sources/App.swift')).toBe('swift');
    expect(languageForPath('build.gradle.kts')).toBe('kotlin');
    expect(languageForPath('Makefile')).toBe('makefile');
    expect(languageForPath('docker/Dockerfile.dev')).toBe('dockerfile');
    expect(languageForPath('.env.local')).toBe('properties');
  });

  it('every language it names is registered, so highlighting works', () => {
    for (const path of ['a.php', 'a.ex', 'Dockerfile', 'a.proto', 'a.kt', 'a.cs', 'a.scss']) {
      expect(highlightLine('x = 1', languageForPath(path))).toContain('hljs-');
    }
  });

  it('is case-insensitive on the extension', () => {
    expect(languageForPath('README.MD')).toBe('markdown');
  });

  it('returns null for unknown or extensionless files', () => {
    expect(languageForPath('LICENSE')).toBeNull();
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

describe('highlightBlock', () => {
  it('keeps a block comment coloured on every line, each line standing alone', () => {
    const lines = ['/* one', '   two */', 'const x = 1;'];
    const out = highlightBlock(lines, 'javascript');
    expect(out).toHaveLength(3);
    expect(out[0]).toMatch(/^<span class="hljs-comment">\/\* one<\/span>$/);
    expect(out[1]).toMatch(/^<span class="hljs-comment"> {3}two \*\/<\/span>$/);
    expect(out[2]).toContain('hljs-keyword');
    // Strip the tags and the text is the line again.
    const text = (h: string) => h.replace(/<[^>]+>/g, '');
    expect(out.map(text)).toEqual(['/* one', '   two */', 'const x = 1;']);
  });

  it('keeps empty lines, and escapes when the language is unknown', () => {
    expect(highlightBlock(['a', '', 'b'], 'python')).toHaveLength(3);
    expect(highlightBlock(['<b>'], null)).toEqual(['&lt;b&gt;']);
  });
});

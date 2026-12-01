import { describe, it, expect } from 'vitest';
import { renderInline, renderMarkdown } from './markdown';

describe('renderInline', () => {
  it('formats emphasis, code and links', () => {
    expect(renderInline('**bold** and *it* and `a*b*c` ~~x~~')).toBe(
      '<strong>bold</strong> and <em>it</em> and <code>a*b*c</code> <del>x</del>',
    );
    expect(renderInline('[site](https://x.dev)')).toBe(
      '<a href="https://x.dev" title="https://x.dev">site</a>',
    );
  });

  it('never emits markup from the source', () => {
    expect(renderInline('<script>alert(1)</script> & "q"')).toBe('alert(1) &amp; &quot;q&quot;');
    expect(renderInline('[x](javascript:alert(1))')).toBe('x');
    expect(renderInline('[x](https://a.dev/"onmouseover="y)')).not.toContain('"onmouseover');
    expect(renderInline('`<b>`')).toBe('<code>&lt;b&gt;</code>');
  });

  it('turns images into alt text and links bare URLs', () => {
    expect(renderInline('![Logo](logo.png)')).toBe('Logo');
    expect(renderInline('see https://a.dev/x.')).toBe(
      'see <a href="https://a.dev/x" title="https://a.dev/x">https://a.dev/x</a>.',
    );
  });

  it('leaves snake_case words alone', () => {
    expect(renderInline('a snake_case_name here')).toBe('a snake_case_name here');
  });
});

describe('renderMarkdown', () => {
  it('renders headings, paragraphs and rules', () => {
    expect(renderMarkdown('# Title\n\nSome\ntext\n\n---\n\nSub\n===')).toBe(
      '<h1>Title</h1>\n<p>Some text</p>\n<hr>\n<h1>Sub</h1>',
    );
  });

  it('renders fenced code verbatim', () => {
    expect(renderMarkdown('```sh\nmake <dev> **x**\n```')).toBe(
      '<pre><code>make &lt;dev&gt; **x**</code></pre>',
    );
  });

  it('renders nested and task lists', () => {
    expect(renderMarkdown('- a\n  - b\n- [x] done\n\n1. one\n2. two')).toBe(
      '<ul><li>a<ul><li>b</li></ul></li><li>☑ done</li></ul>\n<ol><li>one</li><li>two</li></ol>',
    );
  });

  it('renders tables and quotes', () => {
    expect(renderMarkdown('| A | B |\n|---|:-:|\n| 1 | 2 |')).toBe(
      '<table><thead><tr><th>A</th><th>B</th></tr></thead><tbody><tr><td>1</td><td>2</td></tr></tbody></table>',
    );
    expect(renderMarkdown('> quoted **text**')).toBe(
      '<blockquote><p>quoted <strong>text</strong></p></blockquote>',
    );
  });

  it('keeps only the text of raw HTML blocks', () => {
    expect(renderMarkdown('<p align="center">\n  <img src="x.png">\n  <b>Hello</b>\n</p>')).toBe(
      '<p>Hello</p>',
    );
  });
});

//! A small Markdown → HTML renderer for viewing READMEs.
//!
//! Safety first: the app's webview can call into the backend, so nothing from
//! the file is ever emitted as markup. All text is escaped, raw HTML tags are
//! dropped (their text kept), images become their alt text, and only
//! http(s)/mailto links get an href. Covers what READMEs mostly use: headings,
//! paragraphs, lists (with nesting by indent), task items, block quotes, fenced
//! and indented code, tables, rules, and inline code / bold / italic /
//! strikethrough / links. Anything fancier degrades to plain text.
//!
//! Comments on pull requests pass options: images become `<img data-src>`
//! placeholders the page loads itself (signed in, through the backend; the
//! renderer never emits a `src`), links relative to the forge are resolved,
//! single line breaks are kept, and code blocks are highlighted.

import { highlightLine } from '$lib/highlight';

export interface MarkdownOptions {
  /** Show images (as `<img data-src>` for the page to load) instead of their alt text. */
  images?: boolean;
  /** Where links and images relative to the forge point: the site
   *  ("https://gitlab.com") and the project ("https://gitlab.com/group/app"). */
  base?: { origin: string; project: string };
  /** Keep single line breaks, as comments on GitHub and GitLab do. */
  breaks?: boolean;
  /** Highlight fenced code that names its language. */
  highlight?: boolean;
}

/** The options for the render in progress (renders don't overlap). */
let opts: MarkdownOptions = {};

function escapeHtml(s: string): string {
  return s
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;')
    .replace(/'/g, '&#39;');
}

/** Drop HTML tags and comments, keeping the text between them. */
function stripTags(s: string): string {
  return s.replace(/<!--[\s\S]*?-->/g, '').replace(/<\/?[a-zA-Z][^>]*>/g, '');
}

function safeHref(url: string): string | null {
  const u = resolveUrl(url.trim());
  return /^(https?:|mailto:)/i.test(u) ? u : null;
}

/** A URL relative to the forge made whole: GitLab writes uploads relative to
 *  the project and other pages relative to the site. */
function resolveUrl(u: string): string {
  const base = opts.base;
  if (!base || /^[a-z][\w+.-]*:/i.test(u)) return u;
  if (u.startsWith('//')) return 'https:' + u;
  if (u.startsWith('/uploads/')) return base.project + u;
  if (u.startsWith('/')) return base.origin + u;
  return u;
}

/** Render inline Markdown in one line (or a joined paragraph) of text. */
export function renderInline(text: string): string {
  // Pull code spans out first so nothing inside them is formatted.
  const codes: string[] = [];
  let s = text.replace(/(`+)([\s\S]*?[^`])\1(?!`)/g, (_m, _ticks, code: string) => {
    codes.push(`<code>${escapeHtml(code.trim())}</code>`);
    return `\uE000${codes.length - 1}\uE000`;
  });

  // Images become their alt text (linked images just show the alt text), or
  // placeholders the page loads. GitLab's `{width=… height=…}` after one goes.
  const images: string[] = [];
  s = s.replace(
    /!\[([^\]]*)\]\(\s*([^)\s]*)(?:\s+"[^"]*")?\s*\)(\{[^}\n]*\})?/g,
    (_m, alt: string, url: string, attrs: string | undefined) => {
      if (!opts.images || !url) return alt;
      const width = attrs?.match(/width\s*=\s*"?(\d+)/)?.[1];
      const raw = url.startsWith('/uploads/') ? url : resolveUrl(url);
      images.push(
        `<img data-src="${escapeHtml(raw)}" alt="${escapeHtml(alt)}"${width ? ` width="${width}"` : ''}>`,
      );
      return `\uE002${images.length - 1}\uE002`;
    },
  );
  s = stripTags(s);

  // Links, kept aside so their URLs aren't formatted.
  const links: string[] = [];
  s = s.replace(
    /\[([^\]]+)\]\(([^()\s]+(?:\([^()\s]*\)[^()\s]*)*)(?:\s+"[^"]*")?\)/g,
    (_m, label: string, url: string) => {
      const href = safeHref(url);
      const inner = formatEmphasis(escapeHtml(label));
      links.push(
        href ? `<a href="${escapeHtml(href)}" title="${escapeHtml(href)}">${inner}</a>` : inner,
      );
      return `\uE001${links.length - 1}\uE001`;
    },
  );
  // Bare URLs.
  s = s.replace(/\bhttps?:\/\/[^\s<>()]+[^\s<>().,;:!?'"]/g, (url) => {
    links.push(`<a href="${escapeHtml(url)}" title="${escapeHtml(url)}">${escapeHtml(url)}</a>`);
    return `\uE001${links.length - 1}\uE001`;
  });

  s = formatEmphasis(escapeHtml(s));
  s = s.replace(/\uE001(\d+)\uE001/g, (_m, i: string) => links[Number(i)]);
  s = s.replace(/\uE000(\d+)\uE000/g, (_m, i: string) => codes[Number(i)]);
  s = s.replace(/\uE002(\d+)\uE002/g, (_m, i: string) => images[Number(i)]);
  return s;
}

/** Bold / italic / strikethrough on already-escaped text. */
function formatEmphasis(s: string): string {
  return s
    .replace(/(\*\*|__)(?=\S)([\s\S]*?\S)\1/g, '<strong>$2</strong>')
    .replace(/(^|[^\w*])\*(?=\S)([^*]*?\S)\*(?!\*)/g, '$1<em>$2</em>')
    .replace(/(^|[^\w_])_(?=\S)([^_]*?\S)_(?!\w)/g, '$1<em>$2</em>')
    .replace(/~~(?=\S)([\s\S]*?\S)~~/g, '<del>$1</del>');
}

const LIST_ITEM = /^(\s*)([-*+]|\d+[.)])\s+(.*)$/;
const FENCE = /^\s*(```+|~~~+)\s*([\w+-]*)/;
const HEADING = /^(#{1,6})\s+(.*?)\s*#*\s*$/;
const RULE = /^\s*([-*_])(\s*\1){2,}\s*$/;
const TABLE_SEP = /^\s*\|?\s*:?-{1,}:?\s*(\|\s*:?-{1,}:?\s*)*\|?\s*$/;

function splitRow(line: string): string[] {
  let l = line.trim();
  if (l.startsWith('|')) l = l.slice(1);
  if (l.endsWith('|')) l = l.slice(0, -1);
  return l.split('|').map((c) => c.trim());
}

/** Render a whole Markdown document to safe HTML. */
export function renderMarkdown(md: string, options?: MarkdownOptions): string {
  if (options === undefined) return renderBlocks(md);
  const outer = opts;
  opts = options;
  try {
    return renderBlocks(md);
  } finally {
    opts = outer;
  }
}

/** A fenced block: highlighted when asked and its language is known, and a
 *  GitLab / GitHub suggestion shown as one. */
function codeBlock(body: string, lang: string): string {
  const suggestion = /^suggestion\b/i.test(lang);
  const language = suggestion ? null : lang.toLowerCase() || null;
  const inner = opts.highlight
    ? body
        .split('\n')
        .map((l) => highlightLine(l, language))
        .join('\n')
    : escapeHtml(body);
  const pre = `<pre><code${language && opts.highlight ? ` class="language-${escapeHtml(language)}"` : ''}>${inner}</code></pre>`;
  return suggestion
    ? `<div class="suggestion"><div class="suggestion-head">Suggested change</div>${pre}</div>`
    : pre;
}

function renderBlocks(md: string): string {
  const lines = md.replace(/\r\n?/g, '\n').split('\n');
  const out: string[] = [];
  let i = 0;

  const isBlank = (l: string | undefined) => l === undefined || l.trim() === '';
  /** Lines that start a block of their own, and so end a paragraph. */
  const startsBlock = (l: string) =>
    FENCE.test(l) ||
    HEADING.test(l) ||
    RULE.test(l) ||
    LIST_ITEM.test(l) ||
    /^\s*>/.test(l) ||
    /^\s*<\/?[a-zA-Z]/.test(l);

  while (i < lines.length) {
    const line = lines[i];

    if (isBlank(line)) {
      i++;
      continue;
    }

    // Fenced code.
    const fence = line.match(FENCE);
    if (fence) {
      const marker = fence[1];
      const body: string[] = [];
      i++;
      while (i < lines.length && !lines[i].trim().startsWith(marker)) body.push(lines[i++]);
      i++; // closing fence
      out.push(codeBlock(body.join('\n'), fence[2] ?? ''));
      continue;
    }

    // Indented code (4 spaces / a tab), not inside a list.
    if (/^( {4}|\t)/.test(line)) {
      const body: string[] = [];
      while (i < lines.length && (/^( {4}|\t)/.test(lines[i]) || isBlank(lines[i]))) {
        body.push(lines[i].replace(/^( {4}|\t)/, ''));
        i++;
      }
      while (body.length && body[body.length - 1].trim() === '') body.pop();
      out.push(`<pre><code>${escapeHtml(body.join('\n'))}</code></pre>`);
      continue;
    }

    const heading = line.match(HEADING);
    if (heading) {
      const level = heading[1].length;
      out.push(`<h${level}>${renderInline(heading[2])}</h${level}>`);
      i++;
      continue;
    }

    // Setext headings: a line underlined with === or ---.
    if (!startsBlock(line) && /^\s*(=+|-+)\s*$/.test(lines[i + 1] ?? '') && lines[i + 1].trim()) {
      const level = lines[i + 1].trim().startsWith('=') ? 1 : 2;
      out.push(`<h${level}>${renderInline(line.trim())}</h${level}>`);
      i += 2;
      continue;
    }

    if (RULE.test(line)) {
      out.push('<hr>');
      i++;
      continue;
    }

    // Block quote: strip the markers and render the inside as Markdown.
    if (/^\s*>/.test(line)) {
      const body: string[] = [];
      while (i < lines.length && /^\s*>/.test(lines[i])) {
        body.push(lines[i].replace(/^\s*>\s?/, ''));
        i++;
      }
      out.push(`<blockquote>${renderBlocks(body.join('\n'))}</blockquote>`);
      continue;
    }

    // Table: a header row followed by a separator row.
    if (line.includes('|') && TABLE_SEP.test(lines[i + 1] ?? '')) {
      const head = splitRow(line);
      i += 2;
      const rows: string[][] = [];
      while (i < lines.length && !isBlank(lines[i]) && lines[i].includes('|')) {
        rows.push(splitRow(lines[i]));
        i++;
      }
      const th = head.map((c) => `<th>${renderInline(c)}</th>`).join('');
      const trs = rows
        .map(
          (r) =>
            `<tr>${head.map((_, ci) => `<td>${renderInline(r[ci] ?? '')}</td>`).join('')}</tr>`,
        )
        .join('');
      out.push(`<table><thead><tr>${th}</tr></thead><tbody>${trs}</tbody></table>`);
      continue;
    }

    if (LIST_ITEM.test(line)) {
      const block: string[] = [];
      const indent = line.match(LIST_ITEM)![1].length;
      const ordered = /\d/.test(line.match(LIST_ITEM)![2]);
      while (i < lines.length) {
        const l = lines[i];
        // A top-level item of the other kind (- vs 1.) starts a new list.
        const m = l.match(LIST_ITEM);
        if (block.length && m && m[1].length <= indent + 1 && /\d/.test(m[2]) !== ordered) break;
        if (isBlank(l)) {
          // A blank line continues the list only if more of it follows.
          const next = lines[i + 1];
          if (next !== undefined && (LIST_ITEM.test(next) || /^\s{2,}\S/.test(next))) {
            i++;
            continue;
          }
          break;
        }
        if (!LIST_ITEM.test(l) && !/^\s/.test(l) && block.length && startsBlock(l)) break;
        block.push(l);
        i++;
      }
      out.push(renderList(block));
      continue;
    }

    // Raw HTML block: keep only its text.
    if (/^\s*<\/?[a-zA-Z!]/.test(line)) {
      const body: string[] = [];
      while (i < lines.length && !isBlank(lines[i])) body.push(lines[i++]);
      const text = stripTags(body.join('\n')).trim();
      if (text) out.push(`<p>${renderInline(text.replace(/\s*\n\s*/g, ' '))}</p>`);
      continue;
    }

    // Paragraph.
    const para: string[] = [];
    while (
      i < lines.length &&
      !isBlank(lines[i]) &&
      (para.length === 0 || !startsBlock(lines[i]))
    ) {
      para.push(lines[i].trim());
      i++;
    }
    out.push(
      `<p>${opts.breaks ? para.map((l) => renderInline(l)).join('<br>') : renderInline(para.join(' '))}</p>`,
    );
  }

  return out.join('\n');
}

/** Render a run of list lines, nesting by indentation. */
function renderList(block: string[]): string {
  interface Item {
    text: string[];
    children: string[];
  }
  const first = block[0].match(LIST_ITEM)!;
  const baseIndent = first[1].length;
  const ordered = /\d/.test(first[2]);
  const items: Item[] = [];

  for (const l of block) {
    const m = l.match(LIST_ITEM);
    if (m && m[1].length <= baseIndent + 1) {
      items.push({ text: [m[3]], children: [] });
    } else if (items.length) {
      const cur = items[items.length - 1];
      // Deeper list lines (and anything after them) belong to a child list;
      // other indented lines continue the item's text.
      if (m || cur.children.length) cur.children.push(l);
      else cur.text.push(l.trim());
    }
  }

  const tag = ordered ? 'ol' : 'ul';
  const lis = items
    .map((it) => {
      let text = it.text.join(' ');
      let box = '';
      const task = text.match(/^\[([ xX])\]\s+(.*)$/);
      if (task) {
        box = task[1] === ' ' ? '☐ ' : '☑ ';
        text = task[2];
      }
      const kids = it.children.length ? renderList(it.children) : '';
      return `<li>${box}${renderInline(text)}${kids}</li>`;
    })
    .join('');
  return `<${tag}>${lis}</${tag}>`;
}

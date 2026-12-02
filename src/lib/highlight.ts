import hljs from 'highlight.js/lib/core';
import javascript from 'highlight.js/lib/languages/javascript';
import typescript from 'highlight.js/lib/languages/typescript';
import json from 'highlight.js/lib/languages/json';
import css from 'highlight.js/lib/languages/css';
import xml from 'highlight.js/lib/languages/xml';
import rust from 'highlight.js/lib/languages/rust';
import python from 'highlight.js/lib/languages/python';
import go from 'highlight.js/lib/languages/go';
import java from 'highlight.js/lib/languages/java';
import c from 'highlight.js/lib/languages/c';
import cpp from 'highlight.js/lib/languages/cpp';
import bash from 'highlight.js/lib/languages/bash';
import markdown from 'highlight.js/lib/languages/markdown';
import yaml from 'highlight.js/lib/languages/yaml';
import ini from 'highlight.js/lib/languages/ini';
import sql from 'highlight.js/lib/languages/sql';

let registered = false;

/** Register the curated language set once (idempotent, cheap after first call). */
function ensureRegistered(): void {
  if (registered) return;
  hljs.registerLanguage('javascript', javascript);
  hljs.registerLanguage('typescript', typescript);
  hljs.registerLanguage('json', json);
  hljs.registerLanguage('css', css);
  hljs.registerLanguage('xml', xml);
  hljs.registerLanguage('rust', rust);
  hljs.registerLanguage('python', python);
  hljs.registerLanguage('go', go);
  hljs.registerLanguage('java', java);
  hljs.registerLanguage('c', c);
  hljs.registerLanguage('cpp', cpp);
  hljs.registerLanguage('bash', bash);
  hljs.registerLanguage('markdown', markdown);
  hljs.registerLanguage('yaml', yaml);
  hljs.registerLanguage('ini', ini);
  hljs.registerLanguage('sql', sql);
  registered = true;
}

/** File extension → highlight.js language name. Returns null when unknown. */
const EXT_TO_LANG: Record<string, string> = {
  js: 'javascript',
  jsx: 'javascript',
  mjs: 'javascript',
  cjs: 'javascript',
  ts: 'typescript',
  tsx: 'typescript',
  svelte: 'xml',
  vue: 'xml',
  html: 'xml',
  htm: 'xml',
  xml: 'xml',
  json: 'json',
  css: 'css',
  scss: 'css',
  less: 'css',
  rs: 'rust',
  py: 'python',
  go: 'go',
  java: 'java',
  c: 'c',
  h: 'c',
  cc: 'cpp',
  cpp: 'cpp',
  cxx: 'cpp',
  hpp: 'cpp',
  sh: 'bash',
  bash: 'bash',
  zsh: 'bash',
  md: 'markdown',
  markdown: 'markdown',
  yml: 'yaml',
  yaml: 'yaml',
  toml: 'ini',
  ini: 'ini',
  sql: 'sql',
};

/** Resolve the highlight.js language for a file path, or null if unsupported. */
export function languageForPath(path: string): string | null {
  const base = path.split(/[/\\]/).pop() ?? path;
  const dot = base.lastIndexOf('.');
  if (dot < 0) return null;
  const ext = base.slice(dot + 1).toLowerCase();
  return EXT_TO_LANG[ext] ?? null;
}

function escapeHtml(s: string): string {
  return s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
}

/**
 * Highlight a single line of code to safe HTML. Falls back to escaped plain
 * text when the language is unknown or highlighting fails. Highlighting is
 * per-line, so multi-line constructs (block comments, strings) aren't tracked
 * across lines — an acceptable trade-off for diff rendering.
 */
export function highlightLine(content: string, language: string | null): string {
  // Very long lines (minified code, data) are slow to highlight and unreadable
  // as code anyway.
  if (!language || content.length > MAX_HIGHLIGHT_LENGTH) return escapeHtml(content);
  ensureRegistered();
  if (!hljs.getLanguage(language)) return escapeHtml(content);
  // A diff reloads after every staging click or save with mostly the same
  // lines: remember recent results.
  const key = language + '\0' + content;
  const hit = cache.get(key);
  if (hit !== undefined) return hit;
  let html: string;
  try {
    html = hljs.highlight(content, { language, ignoreIllegals: true }).value;
  } catch {
    html = escapeHtml(content);
  }
  if (cache.size >= CACHE_SIZE) cache.delete(cache.keys().next().value as string);
  cache.set(key, html);
  return html;
}

const MAX_HIGHLIGHT_LENGTH = 1000;
const CACHE_SIZE = 20000;
/** Recently highlighted lines, oldest first (a Map keeps insertion order). */
const cache = new Map<string, string>();

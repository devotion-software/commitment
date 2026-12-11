// The common set (about 36 languages: PHP, Ruby, Swift, Kotlin, C#, SCSS, …)
// plus a few more that show up in repos.
import hljs from 'highlight.js/lib/common';
import dockerfile from 'highlight.js/lib/languages/dockerfile';
import scala from 'highlight.js/lib/languages/scala';
import dart from 'highlight.js/lib/languages/dart';
import elixir from 'highlight.js/lib/languages/elixir';
import haskell from 'highlight.js/lib/languages/haskell';
import clojure from 'highlight.js/lib/languages/clojure';
import erlang from 'highlight.js/lib/languages/erlang';
import protobuf from 'highlight.js/lib/languages/protobuf';
import nginx from 'highlight.js/lib/languages/nginx';
import powershell from 'highlight.js/lib/languages/powershell';
import groovy from 'highlight.js/lib/languages/groovy';
import cmake from 'highlight.js/lib/languages/cmake';
import handlebars from 'highlight.js/lib/languages/handlebars';
import twig from 'highlight.js/lib/languages/twig';
import properties from 'highlight.js/lib/languages/properties';
import nix from 'highlight.js/lib/languages/nix';
import julia from 'highlight.js/lib/languages/julia';
import latex from 'highlight.js/lib/languages/latex';

let registered = false;

/** Register the extra languages once (idempotent, cheap after first call). */
function ensureRegistered(): void {
  if (registered) return;
  const extra = {
    dockerfile,
    scala,
    dart,
    elixir,
    haskell,
    clojure,
    erlang,
    protobuf,
    nginx,
    powershell,
    groovy,
    cmake,
    handlebars,
    twig,
    properties,
    nix,
    julia,
    latex,
  };
  for (const [name, lang] of Object.entries(extra)) hljs.registerLanguage(name, lang);
  registered = true;
}

/** File extension → highlight.js language name. */
const EXT_TO_LANG: Record<string, string> = {
  js: 'javascript',
  jsx: 'javascript',
  mjs: 'javascript',
  cjs: 'javascript',
  ts: 'typescript',
  tsx: 'typescript',
  mts: 'typescript',
  cts: 'typescript',
  svelte: 'xml',
  vue: 'xml',
  html: 'xml',
  htm: 'xml',
  xml: 'xml',
  svg: 'xml',
  plist: 'xml',
  xaml: 'xml',
  csproj: 'xml',
  json: 'json',
  jsonc: 'json',
  json5: 'json',
  css: 'css',
  scss: 'scss',
  sass: 'scss',
  less: 'less',
  rs: 'rust',
  py: 'python',
  pyi: 'python',
  go: 'go',
  java: 'java',
  kt: 'kotlin',
  kts: 'kotlin',
  scala: 'scala',
  groovy: 'groovy',
  gradle: 'groovy',
  c: 'c',
  h: 'c',
  cc: 'cpp',
  cpp: 'cpp',
  cxx: 'cpp',
  hpp: 'cpp',
  hh: 'cpp',
  m: 'objectivec',
  mm: 'objectivec',
  cs: 'csharp',
  fs: 'fsharp',
  vb: 'vbnet',
  swift: 'swift',
  php: 'php',
  phtml: 'php',
  rb: 'ruby',
  erb: 'ruby',
  rake: 'ruby',
  gemspec: 'ruby',
  lua: 'lua',
  pl: 'perl',
  pm: 'perl',
  r: 'r',
  dart: 'dart',
  ex: 'elixir',
  exs: 'elixir',
  erl: 'erlang',
  hs: 'haskell',
  clj: 'clojure',
  cljs: 'clojure',
  edn: 'clojure',
  jl: 'julia',
  nix: 'nix',
  tex: 'latex',
  proto: 'protobuf',
  graphql: 'graphql',
  gql: 'graphql',
  sh: 'bash',
  bash: 'bash',
  zsh: 'bash',
  fish: 'bash',
  ps1: 'powershell',
  psm1: 'powershell',
  md: 'markdown',
  mdx: 'markdown',
  markdown: 'markdown',
  yml: 'yaml',
  yaml: 'yaml',
  toml: 'ini',
  ini: 'ini',
  cfg: 'ini',
  conf: 'ini',
  env: 'properties',
  properties: 'properties',
  sql: 'sql',
  diff: 'diff',
  patch: 'diff',
  hbs: 'handlebars',
  handlebars: 'handlebars',
  mustache: 'handlebars',
  twig: 'twig',
  cmake: 'cmake',
  mk: 'makefile',
  wat: 'wasm',
};

/** Whole file names (no useful extension) → language. */
const NAME_TO_LANG: Record<string, string> = {
  dockerfile: 'dockerfile',
  containerfile: 'dockerfile',
  makefile: 'makefile',
  gnumakefile: 'makefile',
  gemfile: 'ruby',
  rakefile: 'ruby',
  podfile: 'ruby',
  brewfile: 'ruby',
  'cmakelists.txt': 'cmake',
  '.bashrc': 'bash',
  '.zshrc': 'bash',
  '.profile': 'bash',
  '.bash_profile': 'bash',
  '.gitconfig': 'ini',
  '.editorconfig': 'ini',
  '.npmrc': 'ini',
  '.env': 'properties',
  'nginx.conf': 'nginx',
};

/** Resolve the highlight.js language for a file path, or null if unsupported. */
export function languageForPath(path: string): string | null {
  const base = path.split(/[/\\]/).pop() ?? path;
  const byName = NAME_TO_LANG[base.toLowerCase()];
  if (byName) return byName;
  if (/^dockerfile\./i.test(base)) return 'dockerfile';
  if (/^\.env\./i.test(base)) return 'properties';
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

/** Above this many characters a block is highlighted line by line instead. */
const MAX_BLOCK_LENGTH = 200_000;

/**
 * Highlight consecutive lines of one file together, so a construct that spans
 * lines (a block comment, a multi-line string, a template literal) keeps its
 * colour on every line, then split the result back into one safe HTML string
 * per line. A token open at a line break is closed at the end of that line and
 * opened again at the start of the next, so each line stands alone.
 */
export function highlightBlock(lines: string[], language: string | null): string[] {
  if (!language || !lines.length) return lines.map((l) => highlightLine(l, language));
  const total = lines.reduce((n, l) => n + l.length + 1, 0);
  if (total > MAX_BLOCK_LENGTH || lines.some((l) => l.length > MAX_HIGHLIGHT_LENGTH)) {
    return lines.map((l) => highlightLine(l, language));
  }
  ensureRegistered();
  if (!hljs.getLanguage(language)) return lines.map((l) => escapeHtml(l));
  // A diff redraws after every staging click with mostly the same hunks.
  const key = language + '\0' + lines.join('\n');
  const hit = blockCache.get(key);
  if (hit) {
    // Most recently used goes last, so it's the last to be dropped.
    blockCache.delete(key);
    blockCache.set(key, hit);
    return hit;
  }
  let html: string;
  try {
    html = hljs.highlight(lines.join('\n'), { language, ignoreIllegals: true }).value;
  } catch {
    return lines.map((l) => escapeHtml(l));
  }
  const out: string[] = [];
  const open: string[] = []; // the <span …> tags open at this point
  let cur = '';
  // highlight.js emits only <span class="…">, </span> and escaped text.
  for (const part of html.split(/(<span[^>]*>|<\/span>|\n)/)) {
    if (!part) continue;
    if (part === '\n') {
      out.push(cur + '</span>'.repeat(open.length));
      cur = open.join('');
    } else if (part.startsWith('<span')) {
      open.push(part);
      cur += part;
    } else if (part === '</span>') {
      open.pop();
      cur += part;
    } else {
      cur += part;
    }
  }
  out.push(cur + '</span>'.repeat(open.length));
  // A trailing empty line, as when the last line ends the text.
  while (out.length < lines.length) out.push('');
  if (blockCache.size >= BLOCK_CACHE_SIZE)
    blockCache.delete(blockCache.keys().next().value as string);
  blockCache.set(key, out);
  return out;
}

const BLOCK_CACHE_SIZE = 300;
/** Recently highlighted blocks, oldest first. */
const blockCache = new Map<string, string[]>();

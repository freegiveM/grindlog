import DOMPurify from 'dompurify';
import hljs from 'highlight.js/lib/core';
import bash from 'highlight.js/lib/languages/bash';
import cpp from 'highlight.js/lib/languages/cpp';
import go from 'highlight.js/lib/languages/go';
import java from 'highlight.js/lib/languages/java';
import javascript from 'highlight.js/lib/languages/javascript';
import python from 'highlight.js/lib/languages/python';
import sql from 'highlight.js/lib/languages/sql';
import typescript from 'highlight.js/lib/languages/typescript';
import { Marked, type Tokens } from 'marked';

// Only the languages used for LeetCode and interview prep, to keep the bundle small.
const LANGUAGES = { bash, cpp, go, java, javascript, python, sql, typescript };
for (const [name, grammar] of Object.entries(LANGUAGES)) hljs.registerLanguage(name, grammar);
const NAMES = Object.keys(LANGUAGES);

const ALIASES: Record<string, string> = {
  js: 'javascript',
  ts: 'typescript',
  py: 'python',
  c: 'cpp',
  'c++': 'cpp',
  cc: 'cpp',
  golang: 'go',
  sh: 'bash',
  shell: 'bash',
  mysql: 'sql',
};

/** Auto-detection is skipped for long blocks. */
const AUTO_LIMIT = 2000;

const escapeHtml = (s: string) =>
  s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');

export function resolveLanguage(lang?: string): string | null {
  const name = lang?.trim().split(/\s+/)[0]?.toLowerCase();
  if (!name) return null;
  const resolved = ALIASES[name] ?? name;
  return NAMES.includes(resolved) ? resolved : null;
}

/** Highlighted HTML of a code block; unknown languages are escaped as plain text. */
export function highlight(code: string, lang?: string): { html: string; language: string | null } {
  const language = resolveLanguage(lang);
  if (language) return { html: hljs.highlight(code, { language }).value, language };
  if (!lang?.trim() && code.length <= AUTO_LIMIT) {
    const auto = hljs.highlightAuto(code, NAMES);
    if (auto.language && auto.relevance >= 5) return { html: auto.value, language: auto.language };
  }
  return { html: escapeHtml(code), language: null };
}

const md = new Marked({
  gfm: true,
  breaks: true,
  renderer: {
    code({ text, lang }: Tokens.Code) {
      const { html, language } = highlight(text, lang);
      const cls = language ? `hljs language-${language}` : 'hljs';
      return `<pre><code class="${cls}">${html}</code></pre>\n`;
    },
  },
});

/** Markdown to HTML, unsanitized. */
export function toHtml(source: string): string {
  return md.parse(source, { async: false }) as string;
}

/** Markdown to HTML that is safe to insert into the page. */
export function renderMarkdown(source: string): string {
  return DOMPurify.sanitize(toHtml(source), { FORBID_TAGS: ['style', 'form', 'input'] });
}

/** Characters and line starts that can change how Markdown renders. */
const MARKUP = /[*_`#>[\]|~<\\]|^\s*(?:[-+]|\d+[.)])\s|^\s*={3,}|^\s*-{3,}/m;

/**
 * Whether `text` needs the Markdown renderer. Plain notes are shown as-is,
 * so the parser and highlighter are only loaded and run when they matter.
 */
export const hasMarkup = (text: string) => MARKUP.test(text);

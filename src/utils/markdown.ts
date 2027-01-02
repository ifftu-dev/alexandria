import DOMPurify from 'dompurify'
import { Marked, type TokenizerAndRendererExtension } from 'marked'
import { formulaAt, formulaSpan, markFormulas } from './formulas/find'
import { sanitizeHtml } from './sanitize'

const escape = (text: string) => text
  .replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;')

/**
 * Takes formulas out of Markdown's reach, so `a_1 * b_1` keeps its underscores
 * and a line of TeX that starts with `-` is not a list.
 */
const formula = (level: 'block' | 'inline'): TokenizerAndRendererExtension => ({
  name: `formula-${level}`,
  level,
  start: source => {
    // A block ends a paragraph only from the start of a line.
    const at = source.search(level === 'block' ? /\n(?:\$\$|\\\[)/ : /\$|\\[([]/)
    return at < 0 ? undefined : level === 'block' ? at + 1 : at
  },
  tokenizer(source) {
    const next = formulaAt(source)
    if (!next) return undefined
    if (level === 'inline') return { type: 'formula-inline', raw: next.source }
    const end = /^[ \t]*(?:\n+|$)/.exec(source.slice(next.source.length))
    return next.block && end ? { type: 'formula-block', raw: next.source + end[0] } : undefined
  },
  renderer: ({ raw }) => {
    const source = raw.trim()
    const span = `${formulaSpan(formulaAt(source)?.block ?? false)}${escape(source)}</span>`
    return level === 'block' ? `<p>${span}</p>\n` : span
  },
})

const extensions = [formula('block'), formula('inline')]
const lesson = new Marked({ extensions })
const plain = new Marked({
  extensions,
  renderer: {
    html: ({ text }) => escape(text),
    link({ href, tokens }) {
      return `<a href="${escape(href)}" target="_blank" rel="noopener noreferrer">${this.parser.parseInline(tokens)}</a>`
    },
    image({ href, text }) {
      const src = /^(https?:|data:|blob:|plugin:)/i.test(href) ? `src="${escape(href)}"` : `src="" data-rel="${escape(href)}"`
      return `<img alt="${escape(text)}" ${src} loading="lazy" />`
    },
  },
})

/**
 * Markdown from a plugin's README or a model's answer, as sanitized HTML. HTML
 * in the source is shown as text, never as markup.
 *
 * Relative image sources (e.g. `screenshots/play.png`) are emitted with an
 * empty `src` and a `data-rel` attribute carrying the original path, so the
 * caller can resolve them to `data:` URLs asynchronously (the main window's
 * CSP forbids the `plugin://` scheme for `<img>`). Absolute/`data:`/`http`
 * image sources pass through unchanged.
 *
 * Formulas wait in `[data-formula]` spans; pair `v-html` with `v-formulas`.
 */
export function renderMarkdown(source: string): string {
  return DOMPurify.sanitize(plain.parse(source, { async: false }).trim(), {
    ALLOWED_TAGS: [
      'h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'p', 'a', 'strong', 'em', 'del', 'code',
      'pre', 'ul', 'ol', 'li', 'blockquote', 'hr', 'img', 'br', 'span',
      'table', 'thead', 'tbody', 'tr', 'th', 'td',
    ],
    ALLOWED_ATTR: ['href', 'target', 'rel', 'src', 'alt', 'loading', 'start', 'data-rel', 'data-formula'],
  })
}

/** Notes never load anything from elsewhere: a picture shows as its description. */
const note = new Marked({
  extensions,
  renderer: {
    html: ({ text }) => escape(text),
    link({ href, tokens }) {
      const label = this.parser.parseInline(tokens)
      return /^(https?:|mailto:)/i.test(href)
        ? `<a href="${escape(href)}" target="_blank" rel="noopener noreferrer">${label}</a>` : label
    },
    image: ({ text }) => escape(text),
    checkbox: ({ checked }) => `<span data-task>${checked ? '☑' : '☐'} </span>`,
  },
})

/** A learner's note as sanitized HTML. Pair `v-html` with `v-formulas`. */
export function renderNote(source: string): string {
  return DOMPurify.sanitize(note.parse(source, { async: false, breaks: true }).trim(), {
    ALLOWED_TAGS: [
      'h1', 'h2', 'h3', 'h4', 'h5', 'h6', 'p', 'a', 'strong', 'em', 'del', 'code',
      'pre', 'ul', 'ol', 'li', 'blockquote', 'hr', 'br', 'span',
      'table', 'thead', 'tbody', 'tr', 'th', 'td',
    ],
    ALLOWED_ATTR: ['href', 'target', 'rel', 'start', 'data-formula', 'data-task'],
  })
}

/**
 * A lesson's text as sanitized HTML. Lessons are written in Markdown, which
 * may hold HTML; one that starts with an HTML tag is taken as HTML throughout.
 */
export function renderLesson(source: string): string {
  if (!/^\s*<(?!img\b)[a-z]/i.test(source)) return sanitizeHtml(lesson.parse(source, { async: false }))
  const page = new DOMParser().parseFromString(sanitizeHtml(source), 'text/html')
  markFormulas(page.body)
  return page.body.innerHTML
}

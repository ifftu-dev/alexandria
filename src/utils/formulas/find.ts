/** One formula as written: its TeX, and whether it stands on its own line. */
export interface Formula { source: string, tex: string, block: boolean }

/** Longer than any formula; also bounds the work one stray `$` can ask for. */
const MAX_LENGTH = 4000
/** What may not stand right before a single `$` that opens a formula. */
const BEFORE = /[\p{L}\p{N}\\$]/u
/** From a single `$` to the next: TeX touches both, and no capital or digit follows. */
const INLINE = /^\$(?![\s$])((?:\\[\s\S]|[^$\\])+)\$(?![\p{Lu}\p{N}$])/u

/**
 * The formula that starts at `at`, or null. `$$…$$` and `\[…\]` stand alone;
 * `$…$` and `\(…\)` sit in the sentence. None runs past a blank line.
 *
 * A dollar sign is more often money or a shell variable than TeX, so a single
 * one has to look like TeX: `$5 to $10` and `$HOME/$USER` stay as written.
 */
export function formulaAt(text: string, at = 0): Formula | null {
  const opening = text.slice(at, at + 2)
  const block = opening === '$$' || opening === '\\['
  if (!block && opening !== '\\(' && opening[0] !== '$') return null
  const [rest = ''] = text.slice(at, at + MAX_LENGTH).split(/\n[ \t]*\n/, 1)
  if (!block && opening[0] === '$') {
    const match = BEFORE.test(text[at - 1] ?? '') ? null : INLINE.exec(rest)
    return match?.[1] && !/\s$/.test(match[1]) ? { source: match[0], tex: match[1], block } : null
  }
  const closing = opening === '$$' ? '$$' : opening === '\\[' ? '\\]' : '\\)'
  const end = rest.indexOf(closing, 2)
  const tex = end < 0 ? '' : rest.slice(2, end).trim()
  return tex ? { source: rest.slice(0, end + 2), tex, block } : null
}

/** Text and formulas in the order they were written. */
export function splitFormulas(text: string): (string | Formula)[] {
  const parts: (string | Formula)[] = []
  const opens = /\$|\\[([]/g
  let from = 0
  for (let match = opens.exec(text); match; match = opens.exec(text)) {
    const formula = formulaAt(text, match.index)
    if (!formula) continue
    parts.push(text.slice(from, match.index), formula)
    from = opens.lastIndex = match.index + formula.source.length
  }
  parts.push(text.slice(from))
  return parts.filter(part => part !== '')
}

/** The opening tag every formula waits in until it is drawn. */
export const formulaSpan = (block: boolean) => `<span data-formula="${block ? 'block' : 'inline'}">`

/** Wraps the formulas in a document's own text, leaving code and links alone. */
export function markFormulas(root: Node, excerpt = false): void {
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT)
  const found: Text[] = []
  while (walker.nextNode()) {
    const node = walker.currentNode as Text
    if (!node.parentElement?.closest('code, pre, a, [data-formula]')) found.push(node)
  }
  for (const node of found) {
    const parts = splitFormulas(node.data)
    if (parts.every(part => typeof part === 'string')) continue
    const standsAlone = (part?: string | Formula) => typeof part === 'object' && part.block && !excerpt
    node.replaceWith(...parts.map((part, i) => {
      if (typeof part === 'string') {
        // A formula on its own line brings its own space: where line breaks
        // are kept, the ones around it would double it.
        const text = standsAlone(parts[i - 1]) ? part.replace(/^\s*\n/, '') : part
        return standsAlone(parts[i + 1]) ? text.replace(/\n\s*$/, '') : text
      }
      const span = document.createElement('span')
      span.dataset.formula = standsAlone(part) ? 'block' : 'inline'
      span.textContent = part.source
      return span
    }))
  }
}

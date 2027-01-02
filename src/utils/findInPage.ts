/** Elements whose text runs on into the text around them. */
const INLINE = /^(?:A|ABBR|B|BDI|BDO|CITE|CODE|DFN|EM|I|INS|KBD|LABEL|MARK|Q|S|SMALL|SPAN|STRONG|SUB|SUP|TIME|U|VAR|WBR)$/
const SKIPPED = 'script, style, noscript, textarea, select, svg, [aria-hidden="true"], [data-find-skip]'

interface Piece { node: Text, start: number }

/** Every place in the visible text of `root` that holds `query`, in reading order, ignoring case. */
export function findInPage(root: Element, query: string): Range[] {
  const wanted = query.trim().toLowerCase()
  if (!wanted) return []
  const ranges: Range[] = []
  let text = ''
  let pieces: Piece[] = []

  const pieceAt = (at: number) => pieces.filter(piece => piece.start <= at).pop()!

  function flush() {
    for (let from = text.indexOf(wanted); from >= 0; from = text.indexOf(wanted, from + wanted.length)) {
      const range = document.createRange()
      const first = pieceAt(from)
      const last = pieceAt(from + wanted.length - 1)
      range.setStart(first.node, from - first.start)
      range.setEnd(last.node, from + wanted.length - last.start)
      ranges.push(range)
    }
    text = ''
    pieces = []
  }

  function read(element: Element) {
    for (const child of element.childNodes) {
      if (child instanceof Text) {
        const lower = child.data.toLowerCase()
        // A letter whose small form is longer would move every place after it.
        const kept = lower.length === child.data.length ? lower : child.data
        pieces.push({ node: child, start: text.length })
        text += kept.replace(/\s/g, ' ')
      } else if (child instanceof Element && !child.matches(SKIPPED)) {
        if (child.checkVisibility && !child.checkVisibility()) continue
        const inline = INLINE.test(child.tagName)
        if (!inline) flush()
        read(child)
        if (!inline) flush()
      }
    }
  }

  read(root)
  flush()
  return ranges
}

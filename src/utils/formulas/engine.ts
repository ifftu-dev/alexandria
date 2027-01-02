import temml from 'temml'
import './formulas.css'

/** Replaces `span`'s text with MathML. False leaves it as it was. */
export function draw(span: HTMLElement, tex: string, block: boolean): boolean {
  const box = document.createElement('span')
  try {
    // `trust: false` refuses links, images, classes and ids from the author.
    temml.render(tex, box, { displayMode: block, throwOnError: true, trust: false, maxExpand: 1000, maxSize: [20, 20] })
  } catch {
    return false
  }
  span.replaceChildren(...box.childNodes)
  return true
}

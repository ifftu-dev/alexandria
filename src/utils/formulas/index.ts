import type { Directive } from 'vue'
import { drawFormulas } from './draw'
import { markFormulas } from './find'

export { drawFormulas } from './draw'

type Text = string | null | undefined

function write(el: HTMLElement, text: Text, excerpt = false) {
  el.textContent = text ?? ''
  markFormulas(el, excerpt)
  void drawFormulas(el)
}

/**
 * `v-formula-text="text"`: an element's plain text, with its formulas drawn.
 * `.excerpt` keeps every formula in the sentence, for text cut to a few lines.
 */
export const vFormulaText: Directive<HTMLElement, Text, 'excerpt'> = {
  created: (el, { value, modifiers }) => write(el, value, modifiers.excerpt),
  updated: (el, { value, oldValue, modifiers }) => { if (value !== oldValue) write(el, value, modifiers.excerpt) },
}

/** `v-formulas="html"`, beside `v-html`: draws the formulas that HTML marks. */
export const vFormulas: Directive<HTMLElement, Text> = {
  mounted: el => void drawFormulas(el),
  updated: (el, { value, oldValue }) => { if (value !== oldValue) void drawFormulas(el) },
}

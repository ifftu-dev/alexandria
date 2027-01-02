import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { defineComponent, h, nextTick, withDirectives } from 'vue'
import { mount } from '@vue/test-utils'
import { drawFormulas, vFormulaText } from '.'
import { markFormulas, splitFormulas } from './find'

const formulas = (text: string) => splitFormulas(text).filter(part => typeof part !== 'string').map(part => part.tex)

describe('splitFormulas', () => {
  it.each([
    ['For $n$ items, $n-1$ passes', ['n', 'n-1']],
    ['the $n$th item, and ($x$).', ['n', 'x']],
    [String.raw`\(a_1 * b_1\) then \[\frac{1}{2}\]`, ['a_1 * b_1', String.raw`\frac{1}{2}`]],
    ['$$\na\n- b\n$$', ['a\n- b']],
    [String.raw`$\text{costs \$5}$`, [String.raw`\text{costs \$5}`]],
    ['क्षेत्रफल $\\pi r^2$ है', ['\\pi r^2']],
  ])('finds the formulas in %j', (text, tex) => expect(formulas(text)).toEqual(tex))

  it.each([
    '$5 one day and $10 the next', 'from $5-$10', '$20k or $25k a year', 'US$5 or 6$', 'echo $HOME/$USER',
    'a $ b $ c', String.raw`\$5 and x$`, '$a\n\nb$', '$$', '$$$$', 'only $one',
  ])('leaves %j as written', text => expect(splitFormulas(text)).toEqual([text]))

  it('loses no text and stays quick on hostile input', () => {
    for (const unit of ['$', '$a', '$$a', String.raw`\(`, String.raw`\[a`, '$a$ ']) {
      const text = unit.repeat(64_000 / unit.length)
      const started = performance.now()
      const parts = splitFormulas(text)
      expect(performance.now() - started).toBeLessThan(2000)
      expect(parts.map(part => typeof part === 'string' ? part : part.source).join('')).toBe(text)
    }
  })
})

describe('drawing', () => {
  beforeEach(() => vi.stubGlobal('MathMLElement', class {}))
  afterEach(() => vi.unstubAllGlobals())

  const draw = async (text: string) => {
    const root = document.createElement('p')
    root.textContent = text
    markFormulas(root)
    await drawFormulas(root)
    return root
  }

  it('turns TeX into MathML and keeps the words around it', async () => {
    const root = await draw(String.raw`Half is $\frac{1}{2}$.`)
    expect(root.querySelector('mfrac')).not.toBeNull()
    expect(root.textContent).toBe('Half is 12.')
  })

  it.each([
    String.raw`$\frac{1}$`, String.raw`$\href{https://evil.example}{x}$`, String.raw`$\includegraphics{x.png}$`,
    String.raw`$\def\a{\b\b}\a$`, String.raw`$\newcommand{\a}{b}\a$`, String.raw`$\notacommand$`,
  ])('keeps the source of %s', async text => {
    const root = await draw(text)
    expect(root.querySelector('math')).toBeNull()
    expect(root.querySelector('a, img')).toBeNull()
    expect(root.textContent).toBe(text)
  })

  it('leaves no empty lines around a formula on its own line', () => {
    const root = document.createElement('p')
    root.textContent = 'Before\n\n$$x$$\n\nafter\n\nlast'
    markFormulas(root)
    expect(root.textContent).toBe('Before$$x$$after\n\nlast')
  })

  it('never turns TeX text into markup', async () => {
    const root = await draw(String.raw`$\text{<img src=x onerror=alert(1)>}$ <b>x</b>`)
    expect(root.querySelector('img, b')).toBeNull()
  })

  it('keeps the source where the WebView has no MathML', async () => {
    vi.unstubAllGlobals()
    const root = await draw('$x^2$')
    expect(root.textContent).toBe('$x^2$')
  })

  it('follows the text it is given', async () => {
    const view = mount(defineComponent({
      props: { text: { type: String, default: '' } },
      setup: props => () => withDirectives(h('p'), [[vFormulaText, props.text]]),
    }), { props: { text: 'plain <b>words</b>' } })
    expect(view.text()).toBe('plain <b>words</b>')
    await view.setProps({ text: 'now $x^2$' })
    await nextTick()
    await vi.waitFor(() => expect(view.find('msup').exists()).toBe(true))
  })
})

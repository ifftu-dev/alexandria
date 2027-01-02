import { describe, expect, it } from 'vitest'
import { renderLesson, renderMarkdown } from '../markdown'

const dom = (html: string) => Object.assign(document.createElement('div'), { innerHTML: html })

describe('renderLesson', () => {
  it('renders Markdown, with tables and HTML mixed in', () => {
    const page = dom(renderLesson('# Title\n\nSome **bold** text.\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n<img src="data:image/png;base64,AA" alt="map">'))
    expect(page.querySelector('h1')?.textContent).toBe('Title')
    expect(page.querySelector('strong')?.textContent).toBe('bold')
    expect(page.querySelectorAll('td')).toHaveLength(2)
    expect(page.querySelector('img')?.alt).toBe('map')
  })

  it('takes a lesson that starts with HTML as HTML', () => {
    const page = dom(renderLesson('<p>2 * 3 * 4 costs $x$</p>\n\n    <p>indented</p><pre><code>$a$ # not a title</code></pre>'))
    expect(page.querySelector('em')).toBeNull()
    expect(page.querySelectorAll('p')).toHaveLength(2)
    expect([...page.querySelectorAll('[data-formula]')].map(el => el.textContent)).toEqual(['$x$'])
  })

  it('keeps formulas out of reach of Markdown', () => {
    const page = dom(renderLesson('So $a_1 * b_1 * c_1 < 2$:\n\n$$\nx\n- y_1\n= z\n$$\n\nand `$code$`, \\(p_1\\), \\$5.'))
    expect([...page.querySelectorAll<HTMLElement>('[data-formula]')].map(el => [el.dataset.formula, el.textContent])).toEqual([
      ['inline', '$a_1 * b_1 * c_1 < 2$'], ['block', '$$\nx\n- y_1\n= z\n$$'], ['inline', '\\(p_1\\)'],
    ])
    expect(page.querySelector('em, ul, h1, h2')).toBeNull()
    expect(page.textContent).toContain('$5.')
  })

  it('strips scripts and handlers from both kinds', () => {
    for (const raw of ['hi <script>alert(1)</script><img src=x onerror=alert(1)>', '<p onclick="alert(1)">x</p><script>1</script>', '[x](javascript:alert(1))']) {
      const page = dom(renderLesson(raw))
      expect(page.querySelector('script, [onerror], [onclick], a[href^="javascript"]')).toBeNull()
    }
  })
})

describe('renderMarkdown', () => {
  it('shows HTML as text and leaves relative images for the caller', () => {
    const page = dom(renderMarkdown('<b>x</b> and <script>1</script>\n\n![shot](screenshots/a.png) [site](https://example.org)'))
    expect(page.querySelector('b, script')).toBeNull()
    expect(page.textContent).toContain('<b>x</b>')
    expect(page.querySelector('img')?.getAttribute('data-rel')).toBe('screenshots/a.png')
    expect(page.querySelector('a')?.getAttribute('rel')).toBe('noopener noreferrer')
  })
})

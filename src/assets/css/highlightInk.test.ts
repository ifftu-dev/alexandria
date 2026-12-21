import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'

// Home's metrics ring, weekly bars and Continue learning progress are drawn in
// the highlight ink. Graphics need 3:1 (WCAG 1.4.11) against the card they sit
// on and the muted track behind the progress fill, in every highlight and mode.
const css = readFileSync(join(process.cwd(), 'src/assets/css/main.css'), 'utf8')

function block(selector: string): string {
  const start = css.indexOf(`${selector} {`)
  if (start < 0) throw new Error(`missing ${selector}`)
  return css.slice(start, css.indexOf('}', start))
}

function token(body: string, name: string): string | undefined {
  return new RegExp(`--${name}:\\s*([^;]+);`).exec(body)?.[1]?.trim()
}

function required(body: string, name: string): string {
  const value = token(body, name)
  if (value === undefined) throw new Error(`missing --${name}`)
  return value
}

function channels(value: string): number[] {
  const hex = /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})$/i.exec(value)
  const parts = hex ? hex.slice(1).map((h) => parseInt(h, 16)) : /^rgb\((\d+),\s*(\d+),\s*(\d+)\)$/.exec(value)?.slice(1).map(Number)
  if (!parts) throw new Error(`unparsed colour ${value}`)
  return parts
}

function luminance(value: string): number {
  const weights = [0.2126, 0.7152, 0.0722]
  return channels(value).reduce((sum, c, i) => {
    const s = c / 255
    return sum + (weights[i] ?? 0) * (s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4)
  }, 0)
}

function contrast(a: string, b: string): number {
  const [x, y] = [luminance(a), luminance(b)]
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05)
}

const modes = {
  light: { base: block(':root'), accent: (name: string) => block(`:root[data-accent="${name}"]`) },
  dark: { base: block('.dark'), accent: (name: string) => block(`.dark[data-accent="${name}"]`) },
}
const accents = [...css.matchAll(/:root\[data-accent="([a-z]+)"\]/g)].flatMap((m) => m[1] ?? [])

describe('highlight ink on Home panels', () => {
  it('finds every highlight, and ink follows the highlight unless a palette sets it', () => {
    expect(accents).toEqual(expect.arrayContaining(['emerald', 'lime', 'magenta', 'electric', 'orange', 'black']))
    expect(token(modes.light.base, 'app-primary-ink')).toBe('var(--app-primary)')
  })

  for (const [mode, { base, accent }] of Object.entries(modes)) {
    for (const name of ['default', ...accents]) {
      it(`${name} (${mode}) stands out from the card and the progress track`, () => {
        const body = name === 'default' ? '' : accent(name)
        const ink = token(body, 'app-primary-ink') ?? token(body, 'app-primary') ?? required(base, 'app-primary')
        for (const surface of ['app-card', 'app-muted']) {
          expect(contrast(ink, required(base, surface))).toBeGreaterThanOrEqual(3)
        }
      })
    }
  }
})

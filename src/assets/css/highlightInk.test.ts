import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'

// Home's metrics ring and weekly bars, and accent graphics on cards generally,
// are drawn in the highlight ink. Graphics need 3:1 (WCAG 1.4.11) against the
// card they sit on and the muted track behind a progress fill, in every
// highlight and mode.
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

// Continue learning is filled solid with the highlight. Its text (muted text
// included) needs AA 4.5:1 on the fill; the progress fill and the arrow icons
// need 3:1 against the foreground tint behind them (WCAG 1.4.11).
describe('solid highlight panel', () => {
  const panel = block('.highlight-fill')
  const tint = Number(/--app-muted:\s*color-mix\(in srgb, var\(--highlight-on-fill\) (\d+)%, var\(--highlight-fill\)\)/.exec(panel)?.[1])

  // Later rules win at equal specificity; accent rules outrank the theme ones.
  function resolve(mode: keyof typeof modes, name: string, variable: string): string {
    const layers = [mode === 'dark' && name !== 'default' ? modes.dark.accent(name) : '', name === 'default' ? '' : modes.light.accent(name), mode === 'dark' ? modes.dark.base : '', modes.light.base]
    const value = layers.map((body) => token(body, variable)).find((v) => v !== undefined)
    if (value === undefined) throw new Error(`missing --${variable}`)
    const reference = /^var\(--([a-z-]+)\)$/.exec(value)?.[1]
    return reference ? resolve(mode, name, reference) : value
  }

  function mixed(a: string, b: string, percent: number): string {
    const [x, y] = [channels(a), channels(b)]
    return `rgb(${x.map((c, i) => Math.round((c * percent + (y[i] ?? 0) * (100 - percent)) / 100)).join(', ')})`
  }

  it('reads everything inside in the highlight foreground', () => {
    expect(tint).toBeGreaterThan(0)
    for (const variable of ['app-foreground', 'app-card-foreground', 'app-muted-foreground', 'app-primary-ink', 'app-ring']) {
      expect(token(panel, variable), variable).toBe('var(--highlight-on-fill)')
    }
    expect(token(panel, 'app-card')).toBe('var(--highlight-fill)')
  })

  for (const mode of ['light', 'dark'] as const) {
    for (const name of ['default', ...accents]) {
      it(`${name} (${mode}) keeps text and graphics readable on the fill`, () => {
        const fill = resolve(mode, name, 'app-primary')
        const onFill = resolve(mode, name, 'app-highlight-foreground')
        expect(contrast(onFill, fill)).toBeGreaterThanOrEqual(4.5)
        expect(contrast(onFill, mixed(onFill, fill, tint))).toBeGreaterThanOrEqual(3)
      })
    }
  }
})

// A workspace's icon keeps its own colour while another workspace is open, so
// it cannot read `data-accent`: each highlight's ink has a token of its own.
describe('workspace icon tints', () => {
  const root = [...css.matchAll(/(:root|\.dark) \{([^}]*--tint-indigo[^}]*)\}/g)]
  const tints = Object.fromEntries(root.map((m) => [m[1] === '.dark' ? 'dark' : 'light', m[2] ?? '']))
  for (const mode of ['light', 'dark'] as const) {
    for (const name of ['indigo', ...accents]) {
      it(`${name} (${mode}) stands out from the sidebar, cards and hovered rows`, () => {
        const ink = required(tints[mode] ?? '', `tint-${name}`)
        for (const surface of ['app-background', 'app-card', 'app-muted']) {
          expect(contrast(ink, required(modes[mode].base, surface)), surface).toBeGreaterThanOrEqual(3)
        }
      })
    }
  }
})

// Dark mode has two depths: Pitch (`.dark`) and Full black (`data-depth`).
describe('dark surfaces', () => {
  const pitch = block('.dark')
  const black = block('.dark[data-depth="black"]')
  for (const [name, layers] of [['Pitch', [pitch]], ['Full black', [black, pitch]]] as const) {
    const read = (variable: string) => layers.map(body => token(body, variable)).find(v => v !== undefined) ?? required(pitch, variable)
    it(`${name} keeps text at 4.5:1 and field edges at 3:1 on every surface`, () => {
      for (const surface of ['app-background', 'app-card', 'app-muted']) {
        for (const text of ['app-foreground', 'app-muted-foreground', 'app-error-text']) {
          expect(contrast(read(text), read(surface)), `${text} on ${surface}`).toBeGreaterThanOrEqual(4.5)
        }
        if (surface !== 'app-muted') expect(contrast(read('app-input'), read(surface)), surface).toBeGreaterThanOrEqual(3)
      }
    })
  }
})

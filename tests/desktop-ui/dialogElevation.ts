import { expect, type Locator, type Page } from '@playwright/test'
import { PNG } from 'pngjs'

type Rgb = [number, number, number]

function luminance(rgb: Rgb): number {
  const linear = rgb.map((value) => {
    const channel = value / 255
    return channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4
  })
  return (linear[0] ?? 0) * 0.2126 + (linear[1] ?? 0) * 0.7152 + (linear[2] ?? 0) * 0.0722
}

export function contrast(a: Rgb, b: Rgb): number {
  const [light, dark] = [luminance(a), luminance(b)].sort((x, y) => y - x)
  return ((light ?? 0) + 0.05) / ((dark ?? 0) + 0.05)
}

export function pixel(png: PNG, x: number, y: number): Rgb {
  const offset = (y * png.width + x) * 4
  return [png.data[offset] ?? 0, png.data[offset + 1] ?? 0, png.data[offset + 2] ?? 0]
}

/** The blur radius of each layer of a computed `box-shadow`. */
function shadowBlurs(shadow: string): number[] {
  return shadow.split(/,(?![^(]*\))/).map((layer) => Number(layer.match(/(-?[\d.]+)px/g)?.[2]?.replace('px', '') ?? 0))
}

/** The mean brightness of a small patch in the viewport's top-left corner, well clear of any dialog. */
async function cornerPatch(page: Page): Promise<number> {
  const png = PNG.sync.read(await page.screenshot({ animations: 'disabled', clip: { x: 2, y: 2, width: 8, height: 8 } }))
  let sum = 0
  for (let i = 0; i < png.width * png.height; i++) sum += (png.data[i * 4] ?? 0) + (png.data[i * 4 + 1] ?? 0) + (png.data[i * 4 + 2] ?? 0)
  return sum / (png.width * png.height * 3)
}

/**
 * How much of the page's brightness shows through the scrim, from rendered
 * pixels: the corner of the viewport with the scrim on, against the same
 * corner with the scrim's colour and blur switched off. A black page has no
 * brightness to lose, so a grey swatch stands in for page content, painted
 * directly behind the scrim.
 */
async function scrimShowThrough(page: Page): Promise<number> {
  const backdrop = page.locator('[data-backdrop]').last()
  await backdrop.evaluate((el: HTMLElement) => {
    const swatch = document.createElement('div')
    swatch.dataset.scrimSwatch = ''
    swatch.style.cssText = `position:fixed;left:0;top:0;width:64px;height:64px;background:#c8c8c8;pointer-events:none;z-index:${getComputedStyle(el).zIndex}`
    el.before(swatch)
  })
  const dimmed = await cornerPatch(page)
  await backdrop.evaluate((el: HTMLElement) => {
    el.style.setProperty('background', 'transparent', 'important')
    el.style.setProperty('backdrop-filter', 'none', 'important')
    el.style.setProperty('-webkit-backdrop-filter', 'none', 'important')
  })
  const bare = await cornerPatch(page)
  expect(bare, 'the swatch shows once the scrim is off').toBeCloseTo(200, -1)
  await backdrop.evaluate((el: HTMLElement) => {
    el.style.removeProperty('background')
    el.style.removeProperty('backdrop-filter')
    el.style.removeProperty('-webkit-backdrop-filter')
    document.querySelector('[data-scrim-swatch]')?.remove()
  })
  return dimmed / bare
}

/**
 * The card's left edge at mid-height, from rendered pixels: the card just
 * inside its padding, the border itself and the dimmed page just outside.
 */
async function edgeContrast(page: Page, dialog: Locator): Promise<{ card: number, page: number }> {
  const box = (await dialog.boundingBox())!
  const y = Math.round(box.y + box.height / 2)
  // The 1px border is the pixel whose centre falls inside [x, x + 1].
  const edge = Math.ceil(box.x - 0.5)
  const strip = PNG.sync.read(await page.screenshot({ animations: 'disabled', clip: { x: edge - 8, y, width: 24, height: 1 } }))
  const border = pixel(strip, 8, 0)
  const inside = pixel(strip, 8 + 8, 0)
  const outside = pixel(strip, 8 - 4, 0)
  return { card: contrast(border, inside), page: contrast(border, outside) }
}

/**
 * How much page brightness showed through the scrim before the dialog
 * elevation pass, measured in Chromium and WebKit (light 0.415 to 0.417,
 * dark 0.275 to 0.288), rounded down: a stronger scrim lets less through.
 */
const PREVIOUS_SHOW_THROUGH = { light: 0.4, dark: 0.26 }

/**
 * An open dialog stands off the page: the page behind is dimmed (darker than
 * the scrim was before the elevation pass) and blurred, the card carries an
 * overlay shadow, and its border is visibly distinct from both the card and
 * the dimmed page. Call once the dialog has settled.
 */
export async function expectDialogStandsOff(page: Page, dialog: Locator, theme: 'light' | 'dark'): Promise<void> {
  const backdrop = page.locator('[data-backdrop]').last()
  // Wait for the entrance to settle, so the card's box and colours are final.
  // (The scrim and the card only: a dialog's content may animate for as long as it is open.)
  await expect.poll(() => dialog.evaluate((card) => [card, card.closest('[data-backdrop]')].flatMap((el) => el?.getAnimations() ?? []).length)).toBe(0)
  const blur = await backdrop.evaluate((el) => {
    const css = getComputedStyle(el)
    return css.backdropFilter || css.getPropertyValue('-webkit-backdrop-filter')
  })
  expect(blur).toContain('blur')
  expect(await scrimShowThrough(page)).toBeLessThan(PREVIOUS_SHOW_THROUGH[theme])
  const shadow = await dialog.evaluate((el) => getComputedStyle(el).boxShadow)
  expect(shadow).not.toBe('none')
  // Overlay-level: a soft, wide shadow (at least 24px of blur), well beyond a resting card's.
  expect(Math.max(...shadowBlurs(shadow))).toBeGreaterThanOrEqual(24)
  const edge = await edgeContrast(page, dialog)
  // At least 2:1 against the card it bounds, and the 3:1 non-text contrast (WCAG 1.4.11) against the page it sits on.
  expect(edge.card).toBeGreaterThanOrEqual(2)
  expect(edge.page).toBeGreaterThanOrEqual(3)
}

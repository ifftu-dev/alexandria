import { expect, test, type Page } from '@playwright/test'
import { openShell } from './appShellHelpers'
import { PNG } from 'pngjs'
import { expectDialogStandsOff } from './dialogElevation'

function luminance(rgb: number[]): number {
  const linear = rgb.map((value) => {
    const channel = value / 255
    return channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4
  })
  return (linear[0] ?? 0) * 0.2126 + (linear[1] ?? 0) * 0.7152 + (linear[2] ?? 0) * 0.0722
}

for (const theme of ['light', 'dark']) {
  test(`${theme} form controls stay legible when the OS uses the opposite theme`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: theme === 'dark' ? 'light' : 'dark' })
    await page.goto(`/tests/desktop-ui/?theme=${theme}`)
    const select = page.getByRole('combobox')
    await expect(select).toBeVisible()
    await expect(select).toHaveValue('')
    await expect(page.getByRole('button', { name: 'Set as goal' })).toBeDisabled()
    await expect(select.getByRole('option')).toHaveText(['Software engineer'])
    const foreground = await select.evaluate((element) => getComputedStyle(element).color)
    const pixels = PNG.sync.read(await select.screenshot())
    const offset = (Math.floor(pixels.height / 2) * pixels.width + Math.floor(pixels.width * 0.75)) * 4
    const background = [pixels.data[offset] ?? 0, pixels.data[offset + 1] ?? 0, pixels.data[offset + 2] ?? 0]
    const text = (foreground.match(/[\d.]+/g) ?? []).slice(0, 3).map(Number)
    const light = Math.max(luminance(text), luminance(background))
    const dark = Math.min(luminance(text), luminance(background))
    expect((light + 0.05) / (dark + 0.05)).toBeGreaterThanOrEqual(4.5)
    await select.selectOption('software-engineer')
    await expect(select).toHaveValue('software-engineer')
    await select.focus()
    await page.keyboard.press('Tab')
    await expect(page.getByRole('button', { name: 'Set as goal' })).toBeFocused()
    await expect(page.getByLabel('Invalid name')).toHaveAccessibleDescription('Enter a display name')
    const progress = page.getByRole('progressbar', { name: 'Sample download' })
    const accent = await progress.evaluate((element) => getComputedStyle(element).getPropertyValue('--app-primary'))
    const expected = (accent.match(/[\d.]+/g) ?? []).slice(0, 3).map(Number)
    const bar = PNG.sync.read(await progress.screenshot())
    const filled = (Math.floor(bar.height / 2) * bar.width + Math.floor(bar.width / 4)) * 4
    for (let channel = 0; channel < 3; channel++) {
      expect(Math.abs((bar.data[filled + channel] ?? 0) - (expected[channel] ?? 0))).toBeLessThanOrEqual(2)
    }
  })
}

test('goal picker fits a narrow tiled desktop window', async ({ page }) => {
  await page.setViewportSize({ width: 420, height: 510 })
  await page.goto('/tests/desktop-ui/?theme=dark')
  await expect(page.getByRole('combobox')).toBeVisible()
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth > innerWidth)
  expect(overflow).toBe(false)
})

test('Home add-goal action opens goal selection and closes back to Goals', async ({ page }) => {
  await page.setViewportSize({ width: 600, height: 560 })
  await page.goto('/tests/desktop-ui/?screen=home&theme=dark')
  await page.getByRole('button', { name: /Add a goal/ }).click()
  const dialog = page.getByRole('dialog')
  await expect(dialog).toBeVisible()
  await expect(dialog.getByRole('heading', { name: 'Your goals' })).toBeVisible()
  await dialog.getByRole('searchbox').fill('software')
  await expect(dialog.getByRole('button', { name: 'Add Software engineer to your goals' })).toBeEnabled()
  await page.keyboard.press('Escape')
  await expect(dialog).not.toBeVisible()
  await expect(page.getByTestId('add-goal-empty')).toBeVisible()
  const headerAction = page.getByTestId('add-goal')
  await expect(headerAction).toBeInViewport()
  expect(await headerAction.evaluate((button) => button.scrollWidth <= button.clientWidth)).toBe(true)
})

for (const theme of ['light', 'dark'] as const) {
  test(`${theme}: a long dialog fits a short window, stands off the page and keeps its actions reachable`, async ({ page }) => {
    await page.setViewportSize({ width: 900, height: 600 })
    await page.goto(`/tests/desktop-ui/?theme=${theme}`)
    await page.getByRole('button', { name: 'Open long dialog' }).focus()
    await page.keyboard.press('Enter')
    const dialog = page.getByRole('dialog', { name: 'Long settings dialog' })
    await expect(dialog).toBeVisible()
    await expectDialogStandsOff(page, dialog, theme)
    const bounds = await dialog.boundingBox()
    expect(bounds).not.toBeNull()
    expect(bounds?.y).toBeGreaterThanOrEqual(0)
    expect((bounds?.y ?? 0) + (bounds?.height ?? 0)).toBeLessThanOrEqual(600)
    await expect(dialog.getByRole('button', { name: 'Save settings' })).toBeInViewport()
    await expect(page.getByLabel('Dialog display name')).toBeFocused()
    await page.keyboard.press('Shift+Tab')
    await expect(dialog.getByRole('button', { name: 'Close' })).toBeFocused()
    await page.keyboard.press('Shift+Tab')
    await expect(dialog.getByRole('button', { name: 'Save settings' })).toBeFocused()
    await page.keyboard.press('Tab')
    await expect(dialog.getByRole('button', { name: 'Close' })).toBeFocused()
    await page.keyboard.press('Escape')
    await expect(dialog).not.toBeVisible()
    await expect(page.getByRole('button', { name: 'Open long dialog' })).toBeFocused()
    await expect(page.locator('body')).not.toHaveCSS('overflow', 'hidden')
  })
}

test('Escape closes only the top dialog and preserves the outer scroll lock', async ({ page }) => {
  await page.goto('/tests/desktop-ui/')
  await page.getByRole('button', { name: 'Open long dialog' }).click()
  await page.getByRole('button', { name: 'Open nested dialog' }).focus()
  await page.keyboard.press('Enter')
  const nested = page.getByRole('dialog', { name: 'Nested dialog', exact: true })
  await expect(nested).toBeVisible()
  await expect.poll(() => nested.evaluate(dialog => {
    const { x, y, width, height } = dialog.getBoundingClientRect()
    return dialog.contains(document.elementFromPoint(x + width / 2, y + height / 2))
  })).toBe(true)
  await page.keyboard.press('Escape')
  await expect(page.getByRole('dialog', { name: 'Nested dialog', exact: true })).not.toBeVisible()
  await expect(page.getByRole('dialog', { name: 'Long settings dialog' })).toBeVisible()
  await expect(page.getByRole('button', { name: 'Open nested dialog' })).toBeFocused()
  await expect(page.locator('body')).toHaveCSS('overflow', 'hidden')
  await page.keyboard.press('Escape')
  await expect(page.getByRole('dialog')).not.toBeVisible()
  await expect(page.locator('body')).not.toHaveCSS('overflow', 'hidden')
})

test('a dialog covers compact navigation and its backdrop dismisses it', async ({ page }) => {
  await page.setViewportSize({ width: 420, height: 600 })
  await page.goto('/tests/desktop-ui/')
  await page.getByRole('button', { name: 'Open long dialog' }).click()
  const dialog = page.getByRole('dialog', { name: 'Long settings dialog' })
  await expect(dialog).toBeVisible()
  const navigationCovered = await page.getByRole('navigation').evaluate((nav) => {
    const bounds = nav.getBoundingClientRect()
    const top = document.elementFromPoint(bounds.x + bounds.width / 2, bounds.y + bounds.height / 2)
    return Boolean(top?.closest('[data-backdrop]'))
  })
  expect(navigationCovered).toBe(true)
  await dialog.getByText('Setting 1:', { exact: false }).click()
  await expect(dialog).toBeVisible()
  await page.locator('[data-backdrop]').click({ position: { x: 4, y: 4 } })
  await expect(dialog).not.toBeVisible()
})

/** Fills "About you", whose fields the birthdate must not be blocked by. */
async function fillNames(page: Page) {
  await page.getByRole('textbox', { name: 'Your name' }).fill('Asha Rao')
  await page.getByRole('textbox', { name: 'Username' }).fill('asha_rao')
}

test('onboarding keeps keyboard focus visible on buttons with decorative shadows', async ({ page }) => {
  await page.goto('/tests/desktop-ui/?screen=onboarding')
  const create = page.getByRole('button', { name: 'Get started', exact: true })
  await create.focus()
  await page.keyboard.press('Tab')
  await page.keyboard.press('Shift+Tab')
  await expect(create).toBeFocused()
  await expect(create).toHaveCSS('outline-style', 'solid')
  await expect(create).toHaveCSS('outline-width', '2px')
  await page.keyboard.press('Enter')
  await expect(page.getByRole('heading', { name: 'About you' })).toBeVisible()
  await page.setViewportSize({ width: 700, height: 510 })
  const next = page.getByRole('button', { name: 'Continue', exact: true })
  await next.focus()
  await expect(next).toBeInViewport()
  expect(await page.evaluate(() => document.documentElement.scrollWidth > innerWidth)).toBe(false)
  // Sending an empty form names what is missing and moves focus to the first field.
  await page.keyboard.press('Enter')
  const name = page.getByRole('textbox', { name: 'Your name' })
  await expect(name).toBeFocused()
  await expect(name).toBeInViewport()
  // Fields show focus with a darker neutral edge and a faint halo, never the highlight ring.
  await expect(name).not.toHaveCSS('box-shadow', 'none')
  await expect(name).toHaveCSS('outline-color', 'rgba(0, 0, 0, 0)')
  await expect(name).toHaveAccessibleDescription('Choose a display name to continue.')
  await expect(page.getByRole('textbox', { name: 'Day', exact: true })).toHaveAccessibleDescription(/Enter a valid birthdate/)
  await expect(page.getByRole('textbox', { name: 'Username' })).toHaveAccessibleDescription(/3–32 characters/)
})

for (const theme of ['light', 'dark'] as const) {
  test(`${theme} dashboard hero text contrasts with its entire highlight fill`, async ({ page }) => {
    await openShell(page, '/home', { theme })
    const panel = page.getByTestId('home-widget-hero')
    const hero = panel.locator('.home-hero')
    await expect(hero).toBeVisible()
    const rgb = (css: string) => (css.match(/[\d.]+/g) ?? []).slice(0, 3).map(Number)
    const contrast = (a: number[], b: number[]) => {
      const [light, dark] = [luminance(a), luminance(b)].sort((x, y) => y - x) as [number, number]
      return (light + 0.05) / (dark + 0.05)
    }
    const color = (target: typeof hero, property: 'color' | 'backgroundColor') =>
      target.evaluate((el, key) => getComputedStyle(el)[key], property).then(rgb)
    const eyebrow = await color(hero.locator('p').first(), 'color')
    const title = await color(hero.getByRole('heading'), 'color')
    // The fill as painted, sampled in the panel's top padding across its width.
    const pixels = PNG.sync.read(await panel.screenshot({ animations: 'disabled' }))
    for (const fraction of [0.1, 0.5, 0.9]) {
      const offset = (4 * pixels.width + Math.floor(pixels.width * fraction)) * 4
      const fill = [pixels.data[offset] ?? 0, pixels.data[offset + 1] ?? 0, pixels.data[offset + 2] ?? 0]
      expect(contrast(title, fill)).toBeGreaterThanOrEqual(4.5)
      expect(contrast(eyebrow, fill)).toBeGreaterThanOrEqual(4.5)
    }
    // The call to action is inverted: foreground fill, highlight label.
    const cta = hero.getByRole('button')
    expect(contrast(await color(cta, 'color'), await color(cta, 'backgroundColor'))).toBeGreaterThanOrEqual(4.5)
  })
}

test('phone onboarding respects reduced motion and keeps setup choices in view', async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 800 })
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await page.goto('/tests/desktop-ui/?screen=onboarding&theme=dark&peers=3')
  const create = page.getByRole('button', { name: 'Get started', exact: true })
  await expect(create).toBeInViewport()
  await expect(page.locator('.sf-sky')).toHaveAttribute('data-peers', '3')
  await expect(page.getByRole('button', { name: 'I have a recovery phrase' })).toBeInViewport()
  await expect(page.locator('.sf-peer').first()).toHaveCSS('animation-name', 'none')
  await create.click()
  await expect(page.getByRole('textbox', { name: 'Username' })).toBeInViewport()
  // No stars behind a form, and the ones left in the page stay still.
  await expect(page.locator('.sf-peer').first()).toBeHidden()
  await expect(page.locator('.sf-peer').first()).toHaveCSS('animation-name', 'none')
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(360)
})

for (const width of [360, 1280]) {
  test(`birthdate supports numeric entry, correction and date paste at ${width}px`, async ({ page }, testInfo) => {
    await page.setViewportSize({ width, height: 800 })
    await page.goto('/tests/desktop-ui/?screen=onboarding&theme=dark')
    await page.getByRole('button', { name: 'Get started', exact: true }).click()
    const next = page.getByRole('button', { name: 'Continue', exact: true })
    await fillNames(page)
    const here = page.getByRole('heading', { name: 'About you' })
    const problem = page.getByText(/Enter a valid birthdate/)
    const day = page.getByRole('textbox', { name: 'Day', exact: true })
    const month = page.getByRole('textbox', { name: 'Month', exact: true })
    const year = page.getByRole('textbox', { name: 'Year', exact: true })
    for (const input of [day, month, year]) {
      await expect(input).toHaveAttribute('inputmode', 'numeric')
      expect((await input.boundingBox())!.height).toBeGreaterThanOrEqual(44)
    }
    await day.click()
    await page.keyboard.type('2902')
    await expect(year).toBeFocused()
    await page.keyboard.press('Backspace')
    await expect(month).toBeFocused()
    await page.keyboard.type('021999')
    await expect(problem).toBeVisible()
    await next.click()
    await expect(here).toBeVisible()
    await expect(day).toBeFocused()
    await expect(day).toHaveValue('29')
    await expect(problem).toBeVisible()
    await year.fill('2000')
    await expect(problem).toHaveCount(0)
    await expect(page.getByText('February 29, 2000')).toBeVisible()
    await page.screenshot({ path: testInfo.outputPath('birthday.png'), animations: 'disabled' })
    await day.click()
    await page.keyboard.type('28')
    await expect(day).toHaveValue('28')
    await expect(month).toBeFocused()
    await expect(page.getByText('February 28, 2000')).toBeVisible()
    for (const [text, valid] of [['31/04/1998', false], ['2999-12-31', false], ['1800-04-11', false], ['२०/०६/२०१८', true], ['2000-02-29', true]] as const) {
      await day.evaluate((el, value) => {
        const data = new DataTransfer()
        data.setData('text/plain', value)
        const event = new Event('paste', { bubbles: true, cancelable: true })
        Object.defineProperty(event, 'clipboardData', { value: data })
        el.dispatchEvent(event)
      }, text)
      await expect(problem).toHaveCount(valid ? 0 : 1)
      if (!valid) {
        await next.click()
        await expect(here).toBeVisible()
        await expect(day).toBeFocused()
      }
      if (text === '२०/०६/२०१८') await expect(page.getByText(/Because you're under 18/)).toBeVisible()
    }
    await year.press('Enter')
    await page.getByRole('button', { name: 'Skip', exact: true }).click()
    await expect(page.getByRole('heading', { name: 'Make it yours' })).toBeVisible()
    await page.getByRole('button', { name: 'Back', exact: true }).click()
    await page.getByRole('button', { name: 'Back', exact: true }).click()
    await expect(day).toHaveValue('29')
    await expect(month).toHaveValue('02')
    await expect(year).toHaveValue('2000')
    await expect(page.getByRole('textbox', { name: 'Username' })).toHaveValue('asha_rao')
  })
}

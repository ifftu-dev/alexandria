import { expect, test, type Page } from '@playwright/test'
import { APP_LOCALES, directionOf } from '../../src/locales/meta'
import { horizontalOverflow, navigateShell, openShell } from './appShellHelpers'

async function checkFit(page: Page, selector: string) {
  await page.evaluate(() => document.fonts.ready)
  const clipped = await page.locator(selector).evaluateAll(nodes => nodes.flatMap(el => {
    const box = el.getBoundingClientRect()
    if (!box.width || !box.height) return []
    if (box.left < -1 || box.right > innerWidth + 1 || el.scrollWidth > el.clientWidth + 1)
      return [el.className + ' ' + el.textContent?.trim().slice(0, 35)]
    return []
  }))
  expect.soft(clipped).toEqual([])
}

for (const locale of APP_LOCALES) {
  test(`welcome keeps the tower clear and the language picker reachable in ${locale}`, async ({ page }) => {
    await page.goto(`/tests/desktop-ui/?screen=onboarding&existing=many&locale=${locale}&motion=off`)
    await expect(page.locator('html')).toHaveAttribute('dir', directionOf(locale))
    await expect(page.locator('.onb-title')).toBeVisible()
    for (const [width, height, scale] of [[1024, 768, 'md'], [360, 780, 'md'], [320, 700, 'xl']] as const) {
      await page.setViewportSize({ width, height })
      await page.evaluate(size => { document.documentElement.dataset.fontScale = size }, scale)
      await checkFit(page, '.onb-top, .onb-title, .onb-lead, .onb-welcome__go button, .locale-dd__trigger')
      await expect.poll(() => page.evaluate(() => {
        const title = document.querySelector('.onb-title')!.getBoundingClientRect()
        return [...document.querySelectorAll('.scene__stone')].every(el => {
          const stone = el.getBoundingClientRect()
          return stone.bottom <= title.top || stone.right <= title.left || stone.left >= title.right
        })
      })).toBe(true)
      await page.locator('.locale-dd__trigger').click()
      await expect(page.locator('.locale-dd__menu')).toBeVisible()
      await checkFit(page, '.locale-dd__menu, .locale-dd__item')
      await page.keyboard.press('Escape')
    }
    await page.locator('[data-next]').click()
    await expect(page.locator('.onb-name')).toBeVisible()
    await checkFit(page, '.onb-h2, .onb-form, .onb-field, .onb-foot button')
  })

  test(`phone tabs fit in ${locale}`, async ({ page }) => {
    await openShell(page, '/home', { locale, theme: 'dark', viewport: { width: 360, height: 780 }, motion: 'off', extra: '&platform=ios&resume', covers: true, started: true })
    await expect(page.getByTestId('mobile-tab-home')).toBeVisible()
    await checkFit(page, '.home-greeting, .tab-item span, .ask-tab span, .unreviewed-banner')
    const focus = page.getByTestId('home-focus').locator('span').first()
    await expect(focus).toBeVisible()
    expect(await focus.evaluate(el => el.clientHeight <= parseFloat(getComputedStyle(el).lineHeight) + 1)).toBe(true)
    await page.getByTestId('mobile-tab-ask').click()
    await expect(page.locator('.chat-panel')).toBeVisible()
    await checkFit(page, '.chat-panel, .chat-head-btn')
    await page.locator('.chat-panel > header > button:last-child').click()
    await expect(page.locator('.chat-panel')).toBeHidden()
    for (const [path, selector] of [
      ['/learn?tab=mine', '#learn-panel-mine'], ['/live?tab=upcoming', '#live-panel-upcoming'], ['/more', '[data-testid="more-tools"]'],
    ] as const) {
      await navigateShell(page, path)
      await expect(page.locator(selector)).toBeVisible()
      await page.evaluate(() => document.fonts.ready)
      expect.soft(await horizontalOverflow(page), path).toEqual({ scrollers: [], outside: [] })
    }
    await navigateShell(page, '/home')
    await page.evaluate(() => { document.documentElement.dataset.fontScale = 'xl' })
    await checkFit(page, '.home-greeting, .tab-item span, .ask-tab span, .unreviewed-banner')
  })
}

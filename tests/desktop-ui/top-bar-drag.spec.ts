import { expect, test, type Locator, type Page } from '@playwright/test'

const enabledRegions = '[data-tauri-drag-region]:not([data-tauri-drag-region="false"])'
const player = '/learn/course-sorting'

async function open(page: Page, path: string, theme: string, platform = 'macos') {
  await page.goto(`/tests/desktop-ui/?screen=main-app&path=${path}&theme=${theme}&platform=${platform}`)
  await expect(page.getByRole('button', { name: 'Open search' })).toBeVisible({ timeout: 20_000 })
  await expect.poll(() => page.locator('html').evaluate(el => el.classList.contains('dark'))).toBe(theme === 'dark')
}

async function selectWithMouse(page: Page, element: Locator, word: string) {
  await element.scrollIntoViewIfNeeded()
  const bounds = await element.evaluate((el, text) => {
    const node = el.firstChild!
    const start = node.textContent!.indexOf(text)
    const range = document.createRange()
    range.setStart(node, start)
    range.setEnd(node, start + text.length)
    const rect = range.getBoundingClientRect()
    return { left: rect.left, right: rect.right, y: rect.top + rect.height / 2 }
  }, word)
  await page.mouse.move(bounds.left, bounds.y)
  await page.mouse.down()
  await page.mouse.move(bounds.right, bounds.y, { steps: 12 })
  await page.mouse.up()
  expect(await page.evaluate(() => window.getSelection()?.toString())).toBe(word)
}

test('a narrow lesson keeps the desktop drag strip and goes full-screen on phones', async ({ page }) => {
  await page.setViewportSize({ width: 420, height: 800 })
  for (const platform of ['macos', 'windows', 'linux', 'ios', 'android']) {
    await page.goto(`/tests/desktop-ui/?screen=main-app&path=${player}&platform=${platform}`)
    await expect(page.getByRole('button', { name: /Open chapters/ })).toHaveText(/Bubble sort/, { timeout: 20_000 })
    const strip = page.locator(enabledRegions).filter({ visible: true })
    if (platform === 'ios' || platform === 'android') {
      await expect(page.getByRole('banner')).toBeHidden()
      await expect(strip).toHaveCount(0)
    } else {
      await expect(page.getByRole('banner')).toBeVisible()
      await expect(strip).toHaveCount(1)
    }
  }
})

for (const theme of ['light', 'dark']) {
  test(`only the top bar drags on Home and in the lesson player (${theme})`, async ({ page }) => {
    for (const path of ['/home', player]) {
      await open(page, path, theme)
      await expect(path === player ? page.getByRole('heading', { name: 'Bubble sort' }) : page.getByText('Algorithms foundations').first()).toBeVisible()
      const bar = page.getByRole('banner')
      await expect(bar).toHaveAttribute('data-tauri-drag-region', 'deep')
      await expect(page.locator(enabledRegions)).toHaveCount(1)
      expect(await bar.boundingBox()).toEqual({ x: 0, y: 0, width: page.viewportSize()!.width, height: 48 })
    }
  })

  test(`menus and results opened from the bar exclude their rows and gaps (${theme})`, async ({ page }) => {
    await open(page, '/home', theme)
    const bar = page.getByRole('banner')
    await bar.getByRole('button', { name: /Current theme/ }).click()
    const otherTheme = theme === 'light' ? 'Dark' : 'Light'
    const option = page.getByRole('option', { name: otherTheme })
    await expect(bar.locator('[data-tauri-drag-region="false"]').filter({ has: option })).toBeVisible()
    await option.click()
    await expect(bar.getByRole('button', { name: new RegExp('Current theme: ' + otherTheme, 'i') })).toBeVisible()

    await bar.getByRole('button', { name: /Account menu/ }).click()
    const profile = page.getByTestId('menu-profile')
    await expect(bar.locator('[data-tauri-drag-region="false"]').filter({ has: profile })).toBeVisible()
    await profile.click()
    await expect(page).toHaveURL(/#\/profile$/)

    await bar.getByRole('button', { name: /Notifications/ }).click()
    // The inbox and search results sit outside the strip: no drag region
    // contains them, so they need no opt-out marker.
    const offer = page.getByRole('button', { name: /New offer/ })
    await expect(offer).toBeVisible()
    await expect(page.locator(enabledRegions).filter({ has: offer })).toHaveCount(0)
    await offer.click()
    await expect(bar.getByRole('button', { name: 'Notifications', exact: true })).toBeVisible()

    const search = bar.getByRole('button', { name: 'Open search' })
    await search.click()
    const dialog = page.getByRole('dialog')
    await dialog.getByRole('combobox').fill('Sorting')
    const course = page.getByRole('option', { name: /Sorting algorithms/ })
    await expect(course).toBeVisible()
    await expect(page.locator(enabledRegions).filter({ has: course })).toHaveCount(0)
    await course.click()
    await expect(page).toHaveURL(/#\/courses\/course-sorting$/)
  })

  test(`Windows alone gives the top bar native caption hit testing (${theme})`, async ({ page, browserName }) => {
    for (const platform of ['windows', 'macos', 'linux', 'ios', 'android']) {
      const mobile = platform === 'ios' || platform === 'android'
      const width = platform === 'ios' ? 390 : 360
      await page.setViewportSize(mobile ? { width, height: platform === 'ios' ? 844 : 800 } : { width: 1280, height: 800 })
      await open(page, '/home', theme, platform)
      const bar = page.getByRole('banner')
      await expect(page.locator(enabledRegions)).toHaveCount(mobile ? 0 : 1)
      const regions = await bar.evaluate(el => {
        const region = (node: Element) => getComputedStyle(node).getPropertyValue('app-region')
        return {
          supported: CSS.supports('app-region', 'drag'),
          bar: region(el),
          controls: [...el.querySelectorAll('button')].map(region),
        }
      })
      if (browserName === 'chromium') expect(regions.supported).toBe(true)
      if (platform === 'windows' && regions.supported) {
        expect(regions.bar).toBe('drag')
        expect(new Set(regions.controls)).toEqual(new Set(['no-drag']))
      } else {
        expect(regions.bar).not.toBe('drag')
        expect(regions.controls).not.toContain('no-drag')
      }
    }
  })

  test(`on Windows an open dialog takes the top bar out of caption hit testing (${theme})`, async ({ page, browserName }) => {
    test.skip(browserName !== 'chromium', 'Only Chromium engines compute app-region, as WebView2 does.')
    await open(page, '/home', theme, 'windows')
    const bar = page.getByRole('banner')
    // Across the bar, the topmost box that sets a caption region decides what a
    // press there does. With a dialog open it must never be the bar's drag rule.
    const captionAcrossBar = () => page.evaluate(() => Array.from({ length: 21 }, (_, step) => {
      const x = Math.min(innerWidth - 1, (innerWidth * step) / 20)
      for (const element of document.elementsFromPoint(x, 24)) {
        const region = getComputedStyle(element).getPropertyValue('app-region')
        if (region === 'drag' || region === 'no-drag') return region
      }
      return 'none'
    }))
    expect(await captionAcrossBar()).toContain('drag')

    await bar.getByRole('button', { name: 'Open search' }).click()
    await expect(page.getByRole('dialog')).toBeVisible()
    expect(new Set(await captionAcrossBar())).toEqual(new Set(['no-drag']))
    await page.keyboard.press('Escape')
    await expect(page.getByRole('dialog')).toBeHidden()

    await page.keyboard.press('Control+Shift+Slash')
    await expect(page.getByRole('dialog')).toBeVisible()
    expect(new Set(await captionAcrossBar())).toEqual(new Set(['no-drag']))
    // Every layer teleported out of the app opts out, along with its contents.
    const teleported = await page.evaluate(() => [...document.querySelectorAll('body > :not(#app), body > :not(#app) *')]
      .map(element => getComputedStyle(element).getPropertyValue('app-region'))
      .filter(region => region !== 'no-drag'))
    expect(teleported).toEqual([])
  })

  test(`top-bar controls keep their focus order and pointer targets (${theme})`, async ({ page }) => {
    await open(page, '/home', theme)
    const bar = page.getByRole('banner')
    const button = (name: string | RegExp) => bar.getByRole('button', { name })
    const sidebar = button('Collapse sidebar')
    const learner = bar.getByRole('radio', { name: 'Learner' })
    const instructor = bar.getByRole('radio', { name: 'Instructor' })
    const chat = button('Chat')
    await expect(bar).toHaveAccessibleName('')
    for (const control of [sidebar, button('Workspace: All Learning'), button('Open search'), learner, instructor, button('Help and safety'), button(/Notifications/), chat, button(/Current theme/), button(/Account menu/)]) {
      await page.keyboard.press('Tab')
      await expect(control).toBeFocused()
    }
    // Even a disabled navigation button must stop a press reaching the strip.
    const missed = await bar.locator('button:visible').evaluateAll(buttons => buttons.filter(button => {
      const r = button.getBoundingClientRect()
      const hit = document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2)
      return hit?.closest('button, [data-tauri-drag-region]') !== button || button.hasAttribute('data-tauri-drag-region')
    }).map(button => button.getAttribute('aria-label') ?? button.textContent))
    expect(missed).toEqual([])

    await sidebar.click()
    await expect(button('Expand sidebar')).toBeVisible()
    await instructor.click()
    await expect(instructor).toBeChecked()
    await learner.click()
    await expect(learner).toBeChecked()
    await button('Go back').click()
    await expect(page).toHaveURL(/#\/instructor$/)
    await button('Go forward').click()
    await expect(page).toHaveURL(/#\/home$/)
    await chat.click()
    await expect(page.getByRole('separator')).toBeVisible()
    await expect(page.locator(enabledRegions)).toHaveCount(1)
  })

  test(`lesson text and code select, and a press over the strip dismisses the search dialog (${theme})`, async ({ page }) => {
    await open(page, player, theme)
    const lesson = page.locator('[data-lesson-body]')
    await selectWithMouse(page, lesson.getByText(/Bubble sort compares/), 'compares')
    await selectWithMouse(page, lesson.locator('pre code'), 'left')

    await page.getByRole('button', { name: 'Open search' }).click()
    const dialog = page.getByRole('dialog')
    await expect(dialog).toBeVisible()
    await expect(page.locator(enabledRegions)).toHaveCount(1)
    expect(await page.evaluate(() => Boolean(document.elementFromPoint(200, 20)?.closest('[data-modal-layer]')))).toBe(true)
    await page.mouse.click(200, 20)
    await expect(dialog).toBeHidden()
  })

  test(`the tiled top bar leaves space to grab (${theme})`, async ({ page }) => {
    await page.setViewportSize({ width: 420, height: 400 })
    await open(page, '/home', theme)
    const bar = page.getByRole('banner')
    expect(await bar.boundingBox()).toEqual({ x: 0, y: 0, width: 420, height: 48 })
    // Stay clear of the left-hand macOS window controls.
    expect(await bar.evaluate(el => {
      for (let x = 80; x < innerWidth; x++) {
        const hit = document.elementFromPoint(x, 24)
        if (hit?.closest('button, a, input, [tabindex], [role], [data-tauri-drag-region]') === el) return true
      }
      return false
    })).toBe(true)
  })
}

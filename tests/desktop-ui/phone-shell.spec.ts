import { expect, test } from '@playwright/test'
import {
  PHONES,
  PHONE_BAR_HEIGHT,
  PHONE_DOCK_HEIGHT,
  THEMES,
  appTopBar,
  box,
  chromeAround,
  desktopSidebar,
  horizontalOverflow,
  navigateShell,
  openShell,
  phoneDock,
  routeRoot,
  shown,
  tabBar,
} from './appShellHelpers'

// Phone chrome spec, ticket 01: full-screen task routes drop the app bars,
// immersive routes meet the tab bar with no empty band, persistent chrome fits
// the budget, tab labels are readable, landscape does not overflow, and
// desktop keeps its layout.

const CALL_ROUTES = ['/tutoring/session-fixture', '/interview-call/session-fixture', '/interviews/interview-fixture', '/panel/interview-fixture']
const BROWSE_ROUTES = ['/home', '/courses', '/courses/course-sorting', '/classrooms']
const BAR_ROUTES = [...BROWSE_ROUTES, '/settings', '/settings/personalization', '/classrooms/classroom-fixture']

for (const viewport of PHONES) {
  for (const theme of THEMES) {
    test(`full-screen tasks drop both app bars, other routes keep them (${viewport.width}x${viewport.height}, ${theme})`, async ({ page }) => {
      await openShell(page, '/home', { theme, viewport, call: false })
      for (const path of BAR_ROUTES) {
        await navigateShell(page, path)
        await expect(appTopBar(page), `top bar on ${path}`).toBeVisible()
        await expect(tabBar(page), `tab bar on ${path}`).toBeVisible()
      }
      await navigateShell(page, '/learn/course-sorting')
      expect(await shown(appTopBar(page)), 'top bar on /learn/course-sorting').toBe(false)
      expect(await shown(tabBar(page)), 'tab bar on /learn/course-sorting').toBe(false)

      await openShell(page, CALL_ROUTES[0]!, { theme, viewport, call: true })
      for (const path of CALL_ROUTES) {
        await navigateShell(page, path)
        expect(await shown(appTopBar(page)), `top bar on ${path}`).toBe(false)
        expect(await shown(tabBar(page)), `tab bar on ${path}`).toBe(false)
      }
    })

    test(`Settings and classrooms meet the dock with no gap (${viewport.width}x${viewport.height}, ${theme})`, async ({ page }) => {
      await openShell(page, '/settings', { theme, viewport, call: false })
      const dock = (await box(phoneDock(page)))!
      const bar = (await box(tabBar(page)))!
      expect(bar.top - dock.top).toBe(14)
      expect(dock.bottom - bar.bottom).toBe(10)
      expect(dock.bottom).toBe(viewport.height)
      const ask = (await box(tabBar(page).locator('.ask-tab__disc')))!
      expect(ask.top).toBeGreaterThanOrEqual(dock.top)
      expect(ask.top).toBeLessThan(bar.top)

      // Settings section list: page root and section list scroller meet the dock.
      const settingsListBox = (await box(routeRoot(page)))!
      expect(Math.abs(settingsListBox.bottom - dock.top)).toBeLessThanOrEqual(1)
      // The scroller holds the hub filters and the section nav, so it fills to the dock.
      const settingsNavBox = (await box(page.locator('main [data-settings-list]')))!
      expect(Math.abs(settingsNavBox.bottom - dock.top)).toBeLessThanOrEqual(1)

      // Settings one section: scrollable body meets the dock once settle-in finishes.
      await navigateShell(page, '/settings/personalization')
      const sectionBody = page.locator('[data-settings-body]')
      await expect(sectionBody).toBeVisible()
      await expect.poll(async () => Math.abs(((await box(sectionBody))?.bottom ?? -999) - dock.top)).toBeLessThanOrEqual(1)

      // Classroom: root and composer bar meet the dock.
      await navigateShell(page, '/classrooms/classroom-fixture')
      const composerInput = page.locator('main textarea')
      await expect(composerInput).toBeVisible()
      const classroomBox = (await box(routeRoot(page)))!
      expect(Math.abs(classroomBox.bottom - dock.top)).toBeLessThanOrEqual(1)
      const composerBar = composerInput.locator('xpath=ancestor::div[contains(@class, "border-t")][1]')
      const composerBox = (await box(composerBar))!
      expect(Math.abs(composerBox.bottom - dock.top)).toBeLessThanOrEqual(1)
    })

    test(`persistent chrome fits the budget on browse and call routes (${viewport.width}x${viewport.height}, ${theme})`, async ({ page }) => {
      await openShell(page, '/home', { theme, viewport, call: false })
      for (const path of BROWSE_ROUTES) {
        await navigateShell(page, path)
        const chrome = await chromeAround(page, page.getByRole('main'))
        expect(chrome.top, `header on ${path}`).toBeLessThanOrEqual(48)
        expect(chrome.bottom, `dock on ${path}`).toBe(PHONE_DOCK_HEIGHT)
      }

      for (const path of ['/tutoring/session-fixture', '/interview-call/session-fixture']) {
        await openShell(page, path, { theme, viewport, call: true })
        const micButton = page.locator('main button[title*="microphone" i], main button[title*="mute" i], main button[title*="Mic" i]').first()
        await expect(micButton).toBeVisible()
        // Call stage sits between the call header and the bottom control bar.
        const stage = page.locator('.stage-region')
        await expect(stage).toBeVisible()
        const chrome = await chromeAround(page, stage)
        expect(chrome.total, `call chrome on ${path}`).toBeLessThanOrEqual(118)
      }
    })

    test(`player footer sits at the viewport bottom with no reserved band (${viewport.width}x${viewport.height}, ${theme})`, async ({ page }) => {
      await openShell(page, '/learn/course-sorting', { theme, viewport, call: false })
      const nextButton = page.getByRole('button', { name: 'Next' })
      await expect(nextButton).toBeVisible()
      const footer = nextButton.locator('xpath=ancestor::div[contains(@class, "border-t")][1]')
      const footerBox = (await box(footer))!
      expect(Math.abs(footerBox.bottom - viewport.height)).toBeLessThanOrEqual(1)
      expect(footerBox.height).toBeLessThanOrEqual(56)
    })

    test(`tab labels are at least 11 px, floating bar fits its budget, and tab order stays (${viewport.width}x${viewport.height}, ${theme})`, async ({ page }) => {
      await openShell(page, '/home', { theme, viewport, call: false })
      const nav = tabBar(page)
      await expect(nav).toBeVisible()

      const navBox = (await box(nav))!
      expect(navBox.height).toBe(PHONE_BAR_HEIGHT)

      const buttons = nav.getByRole('button')
      await expect(buttons).toHaveCount(5)
      const selected = nav.locator('[aria-current="page"]')
      await expect(selected).toHaveCount(1)
      const indicatorBottom = await selected.evaluate(el => {
        const style = getComputedStyle(el, '::before')
        return el.getBoundingClientRect().top + parseFloat(style.top) + parseFloat(style.height)
      })
      const icon = (await box(selected.locator('svg')))!
      const label = (await box(selected.locator('span')))!
      expect(indicatorBottom).toBeGreaterThan(navBox.top)
      expect(indicatorBottom).toBeLessThan(icon.top)
      expect(label.top - icon.bottom).toBeGreaterThanOrEqual(2)
      const labels = await buttons.evaluateAll(els =>
        els.map(el => {
          const span = el.querySelector('span')
          return {
            text: span?.textContent?.trim() ?? '',
            fontSize: span ? parseFloat(getComputedStyle(span).fontSize) : 0,
          }
        }),
      )
      expect(labels.map(item => item.text)).toEqual(['Home', 'Courses', 'Ask', 'Live', 'More'])
      for (const item of labels) {
        expect(item.fontSize, `font size for ${item.text}`).toBeGreaterThanOrEqual(11)
      }
    })
  }
}

for (const theme of THEMES) {
  test(`landscape 844x390 on player and call routes has no horizontal overflow (${theme})`, async ({ page }) => {
    const landscape = { width: 844, height: 390 }
    await openShell(page, '/learn/course-sorting', { theme, viewport: landscape, call: false })
    await expect(page.getByRole('button', { name: 'Next' })).toBeVisible()
    expect(await horizontalOverflow(page), 'overflow on /learn/course-sorting').toEqual({ scrollers: [], outside: [] })

    for (const path of ['/tutoring/session-fixture', '/interview-call/session-fixture']) {
      await openShell(page, path, { theme, viewport: landscape, call: true })
      await expect(page.locator('main button').first()).toBeVisible()
      expect(await horizontalOverflow(page), `overflow on ${path}`).toEqual({ scrollers: [], outside: [] })
    }
  })
}

test('desktop 1280x800 keeps top bar and sidebar on player and call routes', async ({ page }) => {
  const desktop = { width: 1280, height: 800 }
  await openShell(page, '/learn/course-sorting', { theme: 'light', viewport: desktop, call: false })
  await expect(appTopBar(page)).toBeVisible()
  await expect(desktopSidebar(page)).toBeVisible()
  expect(await shown(tabBar(page))).toBe(false)

  await openShell(page, CALL_ROUTES[0]!, { theme: 'light', viewport: desktop, call: true })
  for (const path of CALL_ROUTES) {
    await navigateShell(page, path)
    await expect(appTopBar(page), `top bar on ${path}`).toBeVisible()
    await expect(desktopSidebar(page), `sidebar on ${path}`).toBeVisible()
    expect(await shown(tabBar(page)), `tab bar on ${path}`).toBe(false)
  }
})

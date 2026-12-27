import { expect, test, type Locator, type Page } from '@playwright/test'
import {
  desktopSidebar,
  horizontalOverflow,
  openShell,
  tabBar,
} from './appShellHelpers'

const PHONE = { width: 390, height: 844 }
const DESKTOP = { width: 1280, height: 800 }

// Customisation below runs with the floating chat button, which leaves all
// five tab places free (the default raised Ask tab takes one).
async function tabLabels(page: Page): Promise<string[]> {
  return tabBar(page).getByRole('button').evaluateAll(els =>
    els.map(el => el.querySelector('span')?.textContent?.trim() ?? ''),
  )
}

async function pointerDrag(page: Page, handle: Locator, target: Locator): Promise<void> {
  // Both ends must stay above the sticky footer during cross-list swaps.
  await handle.evaluate(el => el.scrollIntoView({ block: 'center', behavior: 'instant' }))
  await target.evaluate(el => el.scrollIntoView({ block: 'nearest', behavior: 'instant' }))
  const from = await handle.boundingBox()
  const to = await target.boundingBox()
  if (!from || !to) throw new Error('drag handle or target has no rendered bounding box')
  const startX = from.x + from.width / 2
  const startY = from.y + from.height / 2
  const endX = to.x + to.width / 2
  const endY = to.y + to.height / 2
  await page.mouse.move(startX, startY)
  await page.mouse.down()
  await page.mouse.move((startX + endX) / 2, (startY + endY) / 2, { steps: 6 })
  await page.mouse.move(endX, endY, { steps: 6 })
  await page.mouse.up()
}

test('default mobile tabs are Home, Learn, Ask, Live, More; More shows Goals, Discussions, Community, and customize deep link', async ({ page }) => {
  await openShell(page, '/home', { viewport: PHONE, call: false })
  await expect(tabBar(page)).toBeVisible()
  // The raised Ask tab (the default chat entry) takes the centre place.
  expect(await tabLabels(page)).toEqual(['Home', 'Learn', 'Ask', 'Live', 'More'])
  // Page root itself must not overflow horizontally (Home contains intentional horizontal rails).
  const homePageOverflow = await page.evaluate(() => document.documentElement.scrollWidth > document.documentElement.clientWidth + 1)
  expect(homePageOverflow).toBe(false)

  // Tap More tab -> lands on /more with Discussions & Community cards and Customize button.
  await tabBar(page).getByRole('button', { name: 'More', exact: true }).click()
  await expect(page.getByTestId('more-card-goals')).toBeVisible()
  await expect(page.getByTestId('more-card-discussions')).toBeVisible()
  await expect(page.getByTestId('more-card-community')).toBeVisible()
  expect(await horizontalOverflow(page)).toEqual({ scrollers: [], outside: [] })

  // Customize navigation deep link opens Settings -> Personalization -> Navigation.
  await page.getByTestId('more-customize-btn').click()
  await expect(page.getByTestId('mobile-active-list')).toBeVisible()
})

test('mobile pointer drag reorder + cross-list swap, save/remount persistence, desktop sidebar independence, and reset', async ({ page }) => {
  await openShell(page, '/settings/personalization?group=navigation', {
    chatEntry: 'floating',
    viewport: PHONE,
    call: false,
    persistSettings: true,
  })
  await expect(page.getByTestId('mobile-active-list')).toBeVisible()
  expect(await tabLabels(page)).toEqual(['Home', 'Learn', 'Goals', 'Live', 'More'])

  // 1. Real pointer drag on handle: drag Learn onto Home to reorder active mobile tabs.
  await pointerDrag(
    page,
    page.getByTestId('mobile-drag-handle-learn'),
    page.getByTestId('mobile-active-item-home'),
  )

  // Save and verify live MobileTabBar reflects new order with More still last.
  await page.getByTestId('nav-save-btn').click()
  await expect.poll(() => tabLabels(page)).toEqual(['Learn', 'Home', 'Goals', 'Live', 'More'])

  // 2. Cross-list drag at 5-tab capacity: drag Discussions from available onto Live to swap.
  await pointerDrag(
    page,
    page.getByTestId('mobile-avail-drag-handle-discussions'),
    page.getByTestId('mobile-active-item-live'),
  )
  await page.getByTestId('nav-save-btn').click()
  await expect.poll(() => tabLabels(page)).toEqual(['Learn', 'Home', 'Goals', 'Discussions', 'More'])

  // 3. Persistence across full page reload / remount (fixture IPC backed by sessionStorage).
  await openShell(page, '/home', {
    chatEntry: 'floating',
    viewport: PHONE,
    call: false,
    persistSettings: true,
  })
  await expect.poll(() => tabLabels(page)).toEqual(['Learn', 'Home', 'Goals', 'Discussions', 'More'])

  // 4. Desktop sidebar independence: open at desktop viewport and verify Home is still first in desktop sidebar,
  //    then hide a desktop item and verify mobile tabs remain untouched.
  await openShell(page, '/settings/personalization?group=navigation', {
    chatEntry: 'floating',
    viewport: DESKTOP,
    call: false,
    persistSettings: true,
  })
  await expect(desktopSidebar(page)).toBeVisible()
  await expect(desktopSidebar(page).getByRole('button', { name: 'Home', exact: true })).toBeVisible()
  await expect(desktopSidebar(page).getByRole('button', { name: 'Discussions', exact: true })).toBeVisible()

  await page.getByTestId('desktop-toggle-discussions').scrollIntoViewIfNeeded()
  await page.getByTestId('desktop-toggle-discussions').click()
  await page.getByTestId('nav-save-btn').click()
  await expect(desktopSidebar(page).getByRole('button', { name: 'Discussions', exact: true })).toHaveCount(0)

  // Switch back to phone viewport: customized mobile tabs stay intact, unaffected by desktop sidebar edit.
  await openShell(page, '/settings/personalization?group=navigation', {
    chatEntry: 'floating',
    viewport: PHONE,
    call: false,
    persistSettings: true,
  })
  await expect.poll(() => tabLabels(page)).toEqual(['Learn', 'Home', 'Goals', 'Discussions', 'More'])

  // 5. Reset restores default mobile tabs and persists across reload.
  await page.getByTestId('nav-reset-btn').scrollIntoViewIfNeeded()
  await page.getByTestId('nav-reset-btn').click()
  await expect.poll(() => tabLabels(page)).toEqual(['Home', 'Learn', 'Goals', 'Live', 'More'])

  await openShell(page, '/home', {
    chatEntry: 'floating',
    viewport: PHONE,
    call: false,
    persistSettings: true,
  })
  await expect.poll(() => tabLabels(page)).toEqual(['Home', 'Learn', 'Goals', 'Live', 'More'])
})

test('desktop sidebar drag reorder persists across reload in Chromium and WebKit', async ({ page }) => {
  const sidebarPrimaryLabels = () =>
    desktopSidebar(page)
      .locator('nav')
      .first()
      .getByRole('button')
      .evaluateAll(els => els.map(el => el.textContent?.trim() ?? ''))

  await openShell(page, '/settings/personalization?group=navigation', {
    chatEntry: 'floating',
    viewport: DESKTOP,
    call: false,
    persistSettings: true,
  })
  await expect(desktopSidebar(page)).toBeVisible()
  const initialLabels = await sidebarPrimaryLabels()
  expect(initialLabels.indexOf('Home')).toBeLessThan(initialLabels.indexOf('Discussions'))

  // Real pointer drag on the desktop drag handle: drag Discussions onto Home.
  await pointerDrag(
    page,
    page.getByTestId('desktop-drag-handle-discussions'),
    page.getByTestId('desktop-item-home'),
  )
  await page.getByTestId('nav-save-btn').click()

  await expect.poll(async () => {
    const labels = await sidebarPrimaryLabels()
    return labels.indexOf('Discussions') < labels.indexOf('Home')
  }).toBe(true)

  // Reload and confirm persisted desktop sidebar order.
  await openShell(page, '/home', {
    chatEntry: 'floating',
    viewport: DESKTOP,
    call: false,
    persistSettings: true,
  })
  await expect(desktopSidebar(page)).toBeVisible()
  await expect.poll(async () => {
    const labels = await sidebarPrimaryLabels()
    return labels.indexOf('Discussions') < labels.indexOf('Home')
  }).toBe(true)
})

test('learner desktop sidebar defaults to Home, Goals, Discussions, Opportunities, Skills & Credentials, Community; a saved order survives reload until reset', async ({ page }) => {
  const LEARNER_DEFAULT = ['Home', 'Goals', 'Discussions', 'Opportunities', 'Skills & Credentials', 'Community']
  const labels = () => desktopSidebar(page).locator('nav').first().getByRole('button')
    .evaluateAll(els => els.map(el => el.textContent?.trim() ?? '').slice(0, 6))
  const open = (path: string) => openShell(page, path, { chatEntry: 'floating', viewport: DESKTOP, call: false, persistSettings: true })

  await open('/settings/personalization?group=navigation')
  await expect(desktopSidebar(page)).toBeVisible()
  await expect.poll(labels).toEqual(LEARNER_DEFAULT)

  await pointerDrag(page, page.getByTestId('desktop-drag-handle-community'), page.getByTestId('desktop-item-home'))
  await page.getByTestId('nav-save-btn').click()
  const saved = ['Community', ...LEARNER_DEFAULT.slice(0, -1)]
  await expect.poll(labels).toEqual(saved)
  await open('/home')
  await expect.poll(labels).toEqual(saved)

  await open('/settings/personalization?group=navigation')
  await page.getByTestId('nav-reset-btn').scrollIntoViewIfNeeded()
  await page.getByTestId('nav-reset-btn').click()
  await expect.poll(labels).toEqual(LEARNER_DEFAULT)
  await open('/home')
  await expect.poll(labels).toEqual(LEARNER_DEFAULT)
})

test.describe('real Chromium touch drag via hasTouch + CDP Input.dispatchTouchEvent', () => {
  test.use({ hasTouch: true })

  test('touch drag reorders mobile tabs on phone, saves, and persists across reload', async ({ page, browserName }) => {
    test.skip(browserName !== 'chromium', 'CDP Input.dispatchTouchEvent is Chromium-only')

    await openShell(page, '/settings/personalization?group=navigation', {
      chatEntry: 'floating',
      viewport: PHONE,
      call: false,
      persistSettings: true,
    })
    await expect(page.getByTestId('mobile-active-list')).toBeVisible()
    expect(await tabLabels(page)).toEqual(['Home', 'Learn', 'Goals', 'Live', 'More'])

    const handle = page.getByTestId('mobile-drag-handle-learn')
    const target = page.getByTestId('mobile-active-item-home')
    await handle.scrollIntoViewIfNeeded()
    await target.scrollIntoViewIfNeeded()
    const from = await handle.boundingBox()
    const to = await target.boundingBox()
    if (!from || !to) throw new Error('touch drag handle or target has no rendered bounding box')

    const startX = Math.round(from.x + from.width / 2)
    const startY = Math.round(from.y + from.height / 2)
    const endX = Math.round(to.x + to.width / 2)
    const endY = Math.round(to.y + to.height / 2)

    const cdp = await page.context().newCDPSession(page)
    await cdp.send('Input.dispatchTouchEvent', {
      type: 'touchStart',
      touchPoints: [{ x: startX, y: startY, id: 1 }],
    })
    const steps = 8
    for (let i = 1; i <= steps; i++) {
      const x = Math.round(startX + ((endX - startX) * i) / steps)
      const y = Math.round(startY + ((endY - startY) * i) / steps)
      await cdp.send('Input.dispatchTouchEvent', {
        type: 'touchMove',
        touchPoints: [{ x, y, id: 1 }],
      })
    }
    await cdp.send('Input.dispatchTouchEvent', {
      type: 'touchEnd',
      touchPoints: [],
    })

    await page.getByTestId('nav-save-btn').click()
    await expect.poll(() => tabLabels(page)).toEqual(['Learn', 'Home', 'Goals', 'Live', 'More'])

    // Reload and confirm persisted order after real touch drag.
    await openShell(page, '/home', {
      chatEntry: 'floating',
      viewport: PHONE,
      call: false,
      persistSettings: true,
    })
    await expect.poll(() => tabLabels(page)).toEqual(['Learn', 'Home', 'Goals', 'Live', 'More'])
  })
})

test('desktop drag previews the insertion point, cancels, and saves section order and pins', async ({ page }) => {
  await openShell(page, '/settings/personalization?group=navigation', {
    chatEntry: 'floating',
    viewport: DESKTOP, persistSettings: true, motion: 'off',
  })
  const home = page.getByTestId('desktop-item-home')
  const handle = page.getByTestId('desktop-drag-handle-discussions')
  await handle.scrollIntoViewIfNeeded()
  const origin = await handle.boundingBox()
  const target = await home.boundingBox()
  if (!origin || !target) throw new Error('Missing sidebar rows')
  await page.mouse.move(origin.x + 10, origin.y + 10)
  await page.mouse.down()
  await page.mouse.move(target.x + 60, target.y + 6, { steps: 6 })
  await expect(home).toHaveAttribute('data-placement', 'before')
  await expect(page.getByTestId('nav-drag-preview')).toContainText('Discussions')
  await page.keyboard.press('Escape')
  await page.mouse.up()
  await expect(page.getByTestId('nav-drag-preview')).toHaveCount(0)
  await expect(page.getByTestId('nav-save-btn')).toBeDisabled()

  await expect(page.getByTestId('section-drag-handle-skill_graph')).toHaveCount(0)
  await expect(page.getByTestId('section-down-tutoring')).toBeEnabled()
  await expect(page.getByTestId('section-down-classrooms')).toBeDisabled()
  const classrooms = page.getByTestId('section-drag-handle-classrooms')
  await pointerDrag(page, classrooms, page.getByTestId('desktop-section-tutoring'))
  await expect(page.locator('[data-drop-zone="desktop-section"]').first()).toHaveAttribute('data-drop-id', 'classrooms')
  await expect(page.getByTestId('nav-save-btn')).toBeEnabled()
  await expect(page.getByTestId('nav-save-btn')).toBeInViewport()
  const pin = page.locator('[data-testid^="topbar-pin-"]').first()
  await pin.click()
  await page.getByTestId('nav-save-btn').click()
  await expect(page.getByText('Navigation layout saved.')).toBeInViewport()
  await expect(page.getByTestId('nav-save-btn')).toBeDisabled()
  await page.reload()
  await expect(pin).toHaveAttribute('aria-pressed', 'true')
  await expect(page.locator('[data-drop-zone="desktop-section"]').first()).toHaveAttribute('data-drop-id', 'classrooms')
  await expect(page.getByTestId('desktop-section-skill_graph')).toBeVisible()
  const sidebar = desktopSidebar(page)
  await expect(sidebar.locator('.sb-pinned .sb-skill-graph')).toBeVisible()
})

test('the whole card lifts and neighboring rows slide into stable slots', async ({ page }, testInfo) => {
  await page.emulateMedia({ reducedMotion: 'no-preference' })
  await openShell(page, '/settings/personalization?group=navigation', {
    chatEntry: 'floating',
    viewport: DESKTOP, theme: 'dark', motion: 'system',
  })
  const home = page.getByTestId('desktop-item-home')
  const goals = page.getByTestId('desktop-item-goals')
  const grip = page.getByTestId('desktop-drag-handle-home')
  await expect(grip).toBeInViewport()
  await grip.hover()
  const first = (await home.boundingBox())!
  const second = (await goals.boundingBox())!
  await page.mouse.down()
  await page.mouse.move(second.x + second.width + 2, second.y + 8, { steps: 5 })
  await page.mouse.move(second.x + second.width + 10, second.y + second.height / 2, { steps: 5 })
  const card = page.getByTestId('nav-drag-preview')
  await expect(card).toContainText('Home')
  await expect(card).not.toHaveCSS('transform', 'none')
  expect(await card.evaluate(el => parseFloat(getComputedStyle(el).width))).toBeCloseTo(first.width, 0)
  await expect.poll(async () => Math.round((await goals.boundingBox())!.y)).toBe(Math.round(first.y))
  await expect.poll(async () => Math.round((await home.boundingBox())!.y)).toBe(Math.round(second.y))
  await page.screenshot({ path: testInfo.outputPath('lifted-navigation.png') })
  await page.mouse.up()
  await expect(card).toHaveCount(0)
  await expect(page.locator('[data-drop-zone="desktop-item"]').first()).toHaveAttribute('data-drop-id', 'goals')
})

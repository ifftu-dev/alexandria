import { expect, test, type Page } from '@playwright/test'
import { box, openShell, pickOption } from './appShellHelpers'

const phone = { width: 360, height: 780 }
const desktop = { width: 1280, height: 800 }

async function openGear(page: Page) {
  await page.getByTestId('home-customize-btn').click()
  const dialog = page.getByRole('dialog', { name: 'Customize Home' })
  await expect(dialog).toBeVisible()
  return dialog
}

const row = (page: Page, id: string) => page.getByTestId(`home-section-row-${id}`)
const section = (page: Page, id: string) => page.getByTestId(`home-widget-${id}`)

test('desktop pairs Learning metrics first with an equal-size Continue learning panel', async ({ page }) => {
  await openShell(page, '/home', { extra: '&platform=macos', viewport: desktop, started: true, motion: 'off' })
  const hero = (await box(section(page, 'hero')))!
  const metrics = (await box(section(page, 'skill_progress')))!
  expect(Math.abs(hero.top - metrics.top)).toBeLessThanOrEqual(1)
  expect(Math.abs(hero.height - metrics.height)).toBeLessThanOrEqual(1)
  expect(metrics.right).toBeLessThan(hero.left)
  expect(Math.abs(hero.width - metrics.width)).toBeLessThanOrEqual(1)
})

for (const viewport of [phone, { width: 844, height: 390 }, { ...phone, width: 310 }]) {
  test(`phone puts Continue learning and Courses before metrics at ${viewport.width}px`, async ({ page }) => {
    await openShell(page, '/home', { extra: '&platform=ios', viewport, started: true, motion: 'off' })
    const hero = (await box(section(page, 'hero')))!
    const metrics = (await box(section(page, 'skill_progress')))!
    const courses = (await box(section(page, 'courses')))!
    expect(courses.top).toBeGreaterThanOrEqual(hero.bottom)
    expect(metrics.top).toBeGreaterThanOrEqual(courses.bottom)
    expect(hero.width).toBe(metrics.width)
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(viewport.width)
  })
}

test('a saved Continue-first order takes precedence and the metrics widget can be hidden', async ({ page }) => {
  const fixture = { extra: '&platform=ios', viewport: phone, started: true, motion: 'off', persistSettings: true } as const
  await openShell(page, '/home', fixture)
  const dialog = await openGear(page)
  await dialog.getByTestId('home-section-up-hero').press('Enter')
  await dialog.getByRole('button', { name: 'Close' }).click()

  await openShell(page, '/home', fixture)
  const hero = (await box(section(page, 'hero')))!
  expect((await box(section(page, 'skill_progress')))!.top).toBeGreaterThanOrEqual(hero.bottom)

  await openGear(page)
  await dialog.getByRole('tab', { name: 'Widgets' }).click()
  await dialog.getByTestId('widget-toggle-skill_progress').click()
  await dialog.getByTestId('widget-save').click()
  await expect(dialog.getByTestId('widget-status')).toBeVisible()
  await dialog.getByRole('button', { name: 'Close' }).click()
  await expect(section(page, 'skill_progress')).toHaveCount(0)
  await expect(section(page, 'hero')).toBeVisible()
})

async function savedSettings(page: Page): Promise<Record<string, string>> {
  return page.evaluate(() => JSON.parse(sessionStorage.getItem('alexandria-fixture-settings') ?? '{}'))
}

async function expectHomePath(page: Page) {
  await expect.poll(() => page.evaluate(() =>
    (window as unknown as { appLayoutFixture: { path: () => string } }).appLayoutFixture.path(),
  )).toBe('/home')
}

test('phone Home edits appearance, language, landing, workspaces, study preferences, and gestures', async ({ page }) => {
  await openShell(page, '/home', { extra: '&platform=ios', viewport: { ...phone, width: 310 }, motion: 'off', persistSettings: true })
  const dialog = await openGear(page)
  await expect.poll(async () => Math.round((await box(dialog))?.width ?? 0)).toBe(310)
  expect((await box(dialog))?.height).toBe(phone.height)

  const checkPanelWidth = async () => {
    const panel = page.getByRole('dialog').getByRole('tabpanel').first()
    const overflowing = await panel.evaluate(el => [el, ...el.querySelectorAll<HTMLElement>('*')]
      .filter(item => item.clientWidth && item.scrollWidth - item.clientWidth > 1 && getComputedStyle(item).overflowX === 'visible')
      .map(item => ({ tag: item.tagName, classes: String(item.className), offset: item.scrollWidth - item.clientWidth })))
    expect(overflowing).toEqual([])
  }

  await dialog.getByRole('radio', { name: 'Stacked' }).check()
  await dialog.getByRole('tab', { name: 'Navigation' }).click()
  await expect(dialog.getByTestId('mobile-active-list')).toBeVisible()
  await expect(dialog.getByTestId('topbar-pin-home')).toBeHidden()
  await dialog.getByTestId('nav-landing-select').selectOption('/home')
  await dialog.getByTestId('nav-save-btn').click()
  await checkPanelWidth()
  await dialog.getByRole('tab', { name: 'Widgets' }).click()
  await expect(dialog.getByTestId('widget-card-continue_learning')).toBeVisible()
  await checkPanelWidth()
  await dialog.getByRole('tab', { name: 'Private workspaces' }).click()
  await dialog.getByTestId('workspace-name-input').getByRole('textbox').fill('Exam prep')
  await dialog.getByTestId('workspace-create-btn').click()
  await expect(dialog.getByText('Exam prep', { exact: true })).toBeVisible()
  await checkPanelWidth()

  await dialog.getByRole('tab', { name: 'Appearance' }).click()
  await pickOption(dialog.getByTestId('appearance-theme-dark'))
  await expect(page.locator('html')).toHaveClass(/dark/)
  await pickOption(dialog.getByTestId('appearance-accent-rose'))
  await pickOption(dialog.getByTestId('appearance-density-compact'))
  await pickOption(dialog.getByTestId('appearance-font-xl'))
  await pickOption(dialog.getByTestId('appearance-progress-accent'))
  await pickOption(dialog.getByTestId('appearance-chat-entry-search'))
  await dialog.getByTestId('appearance-high-contrast').click()
  await dialog.getByTestId('appearance-reduce-transparency').click()
  await dialog.getByRole('button', { name: 'Reduced', exact: true }).click()
  await dialog.getByTestId('haptics-setting').getByRole('switch').click()
  await checkPanelWidth()

  await dialog.getByRole('tab', { name: 'Learning', exact: true }).click()
  await dialog.getByRole('button', { name: 'Extra large' }).click()
  await dialog.getByRole('button', { name: 'Relaxed' }).click()
  await dialog.getByRole('button', { name: 'Wide' }).click()
  await dialog.getByRole('button', { name: 'Serif' }).click()
  await dialog.getByRole('tab', { name: 'Focus', exact: true }).click()
  await dialog.getByRole('switch', { name: 'Focus mode' }).click()
  await dialog.getByRole('switch', { name: 'Auto-hide mobile reading bars' }).click()
  await dialog.getByRole('switch', { name: 'Dim secondary controls' }).click()
  await dialog.getByRole('button', { name: '45 min', exact: true }).first().click()
  await dialog.locator('[data-study-planner]').getByRole('button', { name: 'Intensive' }).click()
  await dialog.locator('[data-revision-deck]').getByRole('button', { name: 'Weekly' }).click()
  await dialog.locator('[data-learning-analytics]').getByRole('button', { name: 'Last 90 days' }).click()
  await checkPanelWidth()

  await dialog.getByRole('tab', { name: /Touch gestures/ }).click()
  await dialog.getByTestId('touch-gestures-toggle').click()
  await dialog.getByTestId('gesture-select-two-finger-swipe-up').selectOption('nav-back')
  await checkPanelWidth()

  await dialog.getByRole('tab', { name: 'Language' }).click()
  await checkPanelWidth()
  await dialog.locator('button[lang="ur"]').click()
  await expect(page.locator('html')).toHaveAttribute('lang', 'ur')
  await expect(page.locator('html')).toHaveAttribute('dir', 'rtl')
  await expect(page.getByRole('dialog')).toBeVisible()
  await checkPanelWidth()
  await expectHomePath(page)

  await expect.poll(() => savedSettings(page)).toMatchObject({
    'ui.home_card_layout_mobile': 'stacked',
    'nav.landing_page_mobile': '/home',
    'ui.theme': 'dark',
    'ui.accent': 'rose',
    'ui.density': 'compact',
    'ui.font_scale': 'xl',
    'ui.cover_progress_color': 'accent',
    'ui.chat_entry': 'search',
    'ui.high_contrast': 'true',
    'ui.reduce_transparency': 'true',
    'ui.motion': 'reduced',
    'ui.haptics': 'false',
    'learning.reader_font_scale': 'xlarge',
    'learning.reader_line_height': 'relaxed',
    'learning.reader_measure': 'wide',
    'learning.reader_font_family': 'serif',
    'learning.focus_mode': 'true',
    'learning.focus_auto_hide_chrome': 'false',
    'learning.focus_dim_distractions': 'true',
    'learning.focus_session_minutes': '45',
    'learning.planner_pace': 'intensive',
    'learning.revision_cadence': 'weekly',
    'learning.analytics_window_days': '90',
    'input.touch_gestures_enabled': 'true',
    'input.touch_gesture_bindings': '{"two-finger-swipe-up":"nav-back"}',
    'user.language': 'ur',
  })
  expect((await savedSettings(page))['nav.landing_page_desktop']).toBeUndefined()
  expect((await savedSettings(page))['ui.home_card_layout_desktop']).toBeUndefined()
})

test('desktop Home edits sidebar, pins, landing and keyboard through accessible tabs', async ({ page }) => {
  await openShell(page, '/home', { extra: '&platform=macos', viewport: desktop, motion: 'off', persistSettings: true })
  const dialog = await openGear(page)
  await dialog.getByRole('tab', { name: 'Navigation' }).click()
  const panel = dialog.getByRole('tabpanel', { name: 'Navigation' })
  await expect(panel.getByText('Desktop sidebar & top bar', { exact: true })).toBeVisible()
  await panel.getByTestId('desktop-toggle-home').click()
  await panel.getByTestId('topbar-pin-home').click()
  await panel.getByTestId('nav-landing-select').selectOption('/home')
  await panel.getByTestId('nav-save-btn').click()
  await expect(panel.getByTestId('nav-landing-select')).toHaveValue('/home')
  await expect.poll(() => savedSettings(page)).toMatchObject({ 'nav.landing_page_desktop': '/home' })
  expect((await savedSettings(page))['nav.landing_page_mobile']).toBeUndefined()

  await dialog.getByRole('tab', { name: 'Navigation' }).press('End')
  const input = dialog.getByRole('tab', { name: /Touch gestures/ })
  await expect(input).toBeFocused()
  await expect(input).toHaveAttribute('aria-selected', 'true')
  const inputPanel = dialog.getByRole('tabpanel', { name: /Touch gestures/ })
  await inputPanel.getByTestId('shortcut-trigger-search').click()
  await inputPanel.getByTestId('shortcut-recorder-search').press('Alt+Shift+J')
  await expect.poll(async () => (await savedSettings(page))['input.keyboard_shortcuts']).toContain('"key":"J"')
  await expectHomePath(page)
})

test('desktop drag and keyboard moves persist per native family and reset to the default', async ({ page }) => {
  const fixture = { viewport: desktop, extra: '&platform=macos', persistSettings: true, motion: 'off' } as const
  await openShell(page, '/home', fixture)
  let dialog = await openGear(page)
  const handle = dialog.getByTestId('home-section-drag-tutorials')
  const from = (await box(handle))!
  const to = (await box(row(page, 'goals')))!
  await page.mouse.move(from.left + from.width / 2, from.top + from.height / 2)
  await page.mouse.down()
  await page.mouse.move(from.left + from.width / 2, to.top + 4, { steps: 6 })
  // Rest on the target well past the edge auto-scroll delay: a pointer in the
  // middle of the list must leave it where it is.
  const body = dialog.locator('[data-modal-body]')
  await expect(row(page, 'goals')).toHaveAttribute('data-placement', 'before')
  await page.waitForTimeout(400)
  expect(await body.evaluate(el => el.scrollTop)).toBe(0)
  await page.mouse.up()
  await expect(row(page, 'goals').locator('xpath=preceding-sibling::*[1]')).toHaveAttribute('data-drop-id', 'tutorials')
  await dialog.getByTestId('home-section-down-goals').press('Enter')
  await expect(row(page, 'goals').locator('xpath=preceding-sibling::*[1]')).toHaveAttribute('data-drop-id', 'courses')
  await dialog.getByRole('button', { name: 'Close' }).click()
  await expect.poll(async () => (await box(section(page, 'tutorials')))!.top).toBeLessThan((await box(section(page, 'courses')))!.top)

  await openShell(page, '/home', { ...fixture, viewport: phone, extra: '&platform=ios' })
  dialog = await openGear(page)
  await expect(row(page, 'tutorials').locator('xpath=preceding-sibling::*[1]')).toHaveAttribute('data-drop-id', 'courses')
  await openShell(page, '/home', { ...fixture, viewport: phone })
  dialog = await openGear(page)
  await expect(row(page, 'goals').locator('xpath=preceding-sibling::*[1]')).toHaveAttribute('data-drop-id', 'courses')
  await dialog.getByTestId('home-section-reset').click()
  await expect(row(page, 'tutorials').locator('xpath=preceding-sibling::*[1]')).toHaveAttribute('data-drop-id', 'courses')
})

test.describe('phone touch', () => {
  test.use({ hasTouch: true })

  test('Home customization fills a landscape phone and keyboard focus reveals the last tab', async ({ page }) => {
    const viewport = { width: 844, height: 390 }
    await openShell(page, '/home', { viewport, extra: '&platform=ios', motion: 'off' })
    const dialog = await openGear(page)
    await expect.poll(async () => Math.round((await box(dialog))?.width ?? 0)).toBe(viewport.width)
    expect(Math.round((await box(dialog))?.height ?? 0)).toBe(viewport.height)
    await dialog.getByRole('tab', { name: 'Home sections' }).press('End')
    const input = dialog.getByRole('tab', { name: /Touch gestures/ })
    await expect(input).toBeFocused()
    await expect(input).toBeInViewport({ ratio: 1 })
    await expect(dialog.getByTestId('touch-gestures-toggle')).toBeVisible()
    await expectHomePath(page)
  })

  test('a touch drag reorders individual Home sections and keeps hidden widgets in the list', async ({ page, browserName }) => {
    test.skip(browserName !== 'chromium', 'Touch drag is driven by Chromium DevTools touch events.')
    await openShell(page, '/home', { viewport: phone, extra: '&platform=ios', started: true, motion: 'off' })
    const dialog = await openGear(page)
    const handle = dialog.getByTestId('home-section-drag-goals')
    await handle.evaluate(el => el.scrollIntoView({ block: 'center', behavior: 'instant' }))
    const from = (await box(handle))!
    const to = (await box(row(page, 'courses')))!
    const x = Math.round(from.left + from.width / 2)
    const client = await page.context().newCDPSession(page)
    await client.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x, y: Math.round(from.top + from.height / 2) }] })
    await client.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: [{ x, y: Math.round(to.top + 4) }] })
    await client.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] })
    await expect(row(page, 'courses').locator('xpath=preceding-sibling::*[1]')).toHaveAttribute('data-drop-id', 'goals')

    await dialog.getByRole('tab', { name: 'Widgets' }).click()
    await dialog.getByTestId('widget-toggle-upcoming_deadlines').click()
    await dialog.getByTestId('widget-save').click()
    await expect(dialog.getByTestId('widget-status')).toBeVisible()
    await dialog.getByRole('tab', { name: 'Home sections' }).click()
    await expect(row(page, 'goals')).toContainText('Hidden')
    await expect(row(page, 'courses').locator('xpath=preceding-sibling::*[1]')).toHaveAttribute('data-drop-id', 'goals')
    await dialog.getByRole('button', { name: 'Close' }).click()
    await expect(section(page, 'upcoming_deadlines')).toHaveCount(0)
  })
})

for (const [name, platform, viewport, theme] of [
  ['desktop', 'macos', desktop, 'light'],
  ['phone', 'ios', { width: 390, height: 844 }, 'dark'],
  ['phone-landscape', 'ios', { width: 844, height: 390 }, 'light'],
] as const) {
  test(`dated learning estimates and resume details on ${name}`, async ({ page }, info) => {
    await page.clock.setFixedTime(new Date(2026, 11, 23, 12))
    await openShell(page, '/home', {
      viewport, theme, instructor: true, started: true, covers: true, motion: 'off',
      extra: `&platform=${platform}&skills=full&homeHistory`,
    })
    const metrics = section(page, 'skill_progress')
    const trend = page.getByTestId('home-learning-trend')
    await expect(metrics.getByTestId('home-confidence')).toHaveText('67%')
    // At a glance: last complete week, the change and seven small bars.
    await expect(metrics.getByTestId('home-weekly-estimate')).toHaveText('2.97 hr')
    await expect(metrics.getByTestId('home-metrics-footer')).toContainText('+1.12 hr vs previous week')
    await expect(metrics.locator('.metrics-bars > span')).toHaveCount(7)
    await expect(trend).toBeHidden()
    await expect(metrics.getByText('Teaching impact', { exact: true })).toBeHidden()
    await page.screenshot({ path: info.outputPath(`home-${name}-compact.png`) })
    const details = metrics.getByRole('button', { name: 'Details' })
    await expect(details).toHaveAttribute('aria-expanded', 'false')
    await details.click()
    await expect(details).toHaveAttribute('aria-expanded', 'true')
    await expect(metrics.getByText('Teaching impact', { exact: true })).toBeVisible()
    await expect(trend.getByTestId('home-learning-hours')).toHaveText('2.97 hr')
    await expect(trend.getByTestId('home-learning-change')).toHaveText('+1.12 hr vs previous week')
    await expect(trend.getByRole('listitem')).toHaveCount(7)
    await expect(trend.getByRole('listitem').nth(3)).toContainText('1 minute')
    await expect(trend).toContainText('Dec 14 – Dec 20, 2026')
    await expect(trend).toContainText('Dec 7 – Dec 13, 2026')
    await expect(page.getByTestId('home-resume').getByTestId('cover-progress')).toBeVisible()
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(viewport.width)

    await page.screenshot({ path: info.outputPath(`home-${name}.png`) })
    if (name === 'phone-landscape') await metrics.screenshot({ path: info.outputPath('home-landscape-metrics.png') })
    if (name === 'phone') {
      await page.getByTestId('home-resume').scrollIntoViewIfNeeded()
      await page.screenshot({ path: info.outputPath('home-phone-resume.png') })
    }

    await metrics.getByRole('link', { name: 'Review skill evidence' }).click()
    await expect(page.getByRole('tab', { name: /^My skills/ })).toHaveAttribute('aria-selected', 'true')
  })
}

test('a profile with no evidence shows a dash and an evidence link', async ({ page }) => {
  await openShell(page, '/home', { viewport: desktop, motion: 'off', extra: '&skills=empty' })
  const metrics = section(page, 'skill_progress')
  await expect(metrics.getByTestId('home-confidence')).toHaveText('—')
  await metrics.getByRole('button', { name: 'Details' }).click()
  await expect(metrics).toContainText('Add a credential or earn one')
  await expect(metrics.getByRole('link', { name: 'Review skill evidence' })).toHaveAttribute('href', /tab=skills/)
})

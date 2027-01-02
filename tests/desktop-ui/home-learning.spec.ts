import { expect, test, type Page } from '@playwright/test'
import { PHONES, THEMES, appTopBar, box, navigateShell, openShell, pickOption, tabBar } from './appShellHelpers'

// Home holds two sections, Courses and Tutorials, with in-progress learning
// first. Covers carry a length pill and, once started, a progress bar; on a
// phone a two-button switch lays both sections side by side (default) or
// stacked, and the choice is stored. Chat opens from an Ask button beside the tabs by
// default, or from search, a floating button, or nowhere.

const PHONE = { width: 360, height: 780 }
const DESKTOP = { width: 1280, height: 800 }

const cards = (page: Page, list: 'home-courses-list' | 'home-tutorials-list') =>
  page.getByTestId(list).getByTestId('home-learning-card')

for (const theme of THEMES) {
  test(`phone Home shows Courses then Tutorials with lengths and time-based progress (${theme})`, async ({ page }) => {
    await openShell(page, '/home', { theme, viewport: PHONE, started: true })
    await expect(page.getByTestId('home-widget-courses')).toBeVisible()
    await expect(page.getByTestId('home-widget-tutorials')).toBeVisible()
    await expect(page.getByTestId('home-widget-recommended')).toHaveCount(0)

    // The started course comes first, with its bar and "33% · 16m left".
    const started = cards(page, 'home-courses-list').first()
    await expect(started).toContainText('Sorting algorithms')
    await expect(started.getByTestId('cover-length')).toHaveText('24m')
    await expect(started.getByTestId('cover-progress')).toHaveAttribute('aria-valuenow', '33')
    await expect(started.getByTestId('course-progress-line')).toHaveText('33% · 16m left')

    // A course not enrolled shows its length but no bar.
    const other = cards(page, 'home-courses-list').filter({ hasText: 'Graph search' })
    await expect(other.getByTestId('cover-progress')).toHaveCount(0)

    // Tutorials read their length as a clock.
    const tutorial = cards(page, 'home-tutorials-list').filter({ hasText: 'Recursion in ten minutes' })
    await expect(tutorial.getByTestId('cover-length')).toHaveText('8:12')

    // The resume card keeps its cover and names the lesson Resume opens.
    await expect(page.getByTestId('home-resume-meta')).toHaveText('Resume lesson · Insertion sort')
    await expect(page.getByTestId('home-resume').getByTestId('cover-progress')).toBeVisible()

    // Nothing but the side-by-side rows scrolls sideways.
    const pageOverflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)
    expect(pageOverflow).toBeLessThanOrEqual(0)
  })
}

for (const viewport of PHONES) {
  test(`phone Home rows align cards with mixed title lengths at ${viewport.width}px`, async ({ page }) => {
    await openShell(page, '/home', { viewport, covers: true, motion: 'off' })

    for (const listId of ['home-courses-list', 'home-tutorials-list'] as const) {
      const list = page.getByTestId(listId)
      const short = cards(page, listId).nth(0)
      const long = cards(page, listId).nth(1)
      const shortTitle = short.getByRole('heading').getByRole('link')
      const longTitle = long.getByRole('heading').getByRole('link')
      await shortTitle.evaluate(el => { el.textContent = 'Sorting' })
      await longTitle.evaluate(el => { el.textContent = 'A practical introduction to sorting algorithms' })
      await page.evaluate(() => document.fonts.ready)

      const titleLines = (el: HTMLElement | SVGElement) => {
        const range = document.createRange()
        range.selectNodeContents(el)
        return range.getClientRects().length
      }
      expect(await shortTitle.evaluate(titleLines)).toBe(1)
      expect(await longTitle.evaluate(titleLines)).toBe(2)
      const shortBottom = (await box(short))!.bottom
      const longBottom = (await box(long))!.bottom
      expect(Math.abs(shortBottom - longBottom), `${listId} card bottoms`).toBeLessThanOrEqual(1)
      const shortByline = (await box(short.getByTestId('course-teaching-byline')))!.top
      const longByline = (await box(long.getByTestId('course-teaching-byline')))!.top
      expect(Math.abs(shortByline - longByline), `${listId} byline tops`).toBeLessThanOrEqual(1)
      const shortMeta = (await box(short.locator('.home-card__meta')))!.top
      const longMeta = (await box(long.locator('.home-card__meta')))!.top
      expect(Math.abs(shortMeta - longMeta), `${listId} metadata tops`).toBeLessThanOrEqual(1)
      await expect(list).toHaveCSS('scroll-snap-type', 'x mandatory')
      await expect(long).toHaveCSS('scroll-snap-align', 'start')
    }
  })
}

test('phone layout switch lays cards side by side or stacked, and remembers the choice', async ({ page }) => {
  await openShell(page, '/home', { viewport: PHONE, persistSettings: true })
  const row = page.getByTestId('home-layout-row')
  const stacked = page.getByTestId('home-layout-stacked')
  await expect(row).toHaveAttribute('aria-checked', 'true')
  for (const button of [row, stacked]) expect((await box(button))!.height).toBeGreaterThanOrEqual(44)

  const firstTwo = async () => {
    const list = cards(page, 'home-courses-list')
    return [await box(list.nth(0)), await box(list.nth(1))]
  }
  await expect.poll(async () => {
    const [first, second] = await firstTwo()
    return first && second ? Math.abs(first.top - second.top) : Infinity
  }).toBeLessThanOrEqual(1)
  const [a, b] = await firstTwo()
  expect(b!.left).toBeGreaterThan(a!.left)

  await stacked.click()
  await expect(stacked).toHaveAttribute('aria-checked', 'true')
  // Cards glide to their new places, so wait for them to settle.
  await expect.poll(async () => {
    const [first, second] = await firstTwo()
    return first && second ? second.top - first.bottom : -Infinity
  }).toBeGreaterThanOrEqual(0)

  // The choice is a stored setting, so a fresh start keeps it.
  await openShell(page, '/home', { viewport: PHONE, persistSettings: true })
  await expect(page.getByTestId('home-layout-stacked')).toHaveAttribute('aria-checked', 'true')
  await page.evaluate(() => sessionStorage.removeItem('alexandria-fixture-settings'))
})

for (const theme of THEMES) {
  test(`desktop Home keeps a grid with no layout switch (${theme})`, async ({ page }) => {
    await openShell(page, '/home', { theme, viewport: DESKTOP, started: true })
    await expect(page.getByTestId('home-widget-courses')).toBeVisible()
    await expect(page.getByTestId('home-layout-switch')).toBeHidden()
    await expect(page.getByTestId('home-widget-recommended')).toHaveCount(0)
    const list = cards(page, 'home-courses-list')
    // Cards rise in one after another; once settled they share a row.
    await expect.poll(async () => Math.abs((await box(list.nth(0)))!.top - (await box(list.nth(1)))!.top)).toBeLessThanOrEqual(1)
    await expect(list.first().getByTestId('cover-progress')).toBeVisible()
  })
}

test('the floating phone bar clears the gesture area, fills the open tab and sets Ask apart', async ({ page }) => {
  await openShell(page, '/home', { viewport: PHONE })
  await page.evaluate(() => document.documentElement.style.setProperty('--sab', '34px'))
  const bar = tabBar(page)
  const bounds = await box(bar)
  expect(bounds!.left).toBeGreaterThanOrEqual(8)
  expect(bounds!.bottom).toBeLessThanOrEqual(PHONE.height - 34)
  expect(await bar.evaluate(el => getComputedStyle(el).borderRadius)).not.toBe('0px')
  const home = page.getByTestId('mobile-tab-home')
  await expect(home).toHaveAttribute('aria-current', 'page')
  expect(await home.evaluate(el => getComputedStyle(el, '::before').opacity)).toBe('1')
  const ask = await box(page.getByTestId('mobile-tab-ask'))
  expect(ask!.left).toBeGreaterThan(bounds!.right)
  expect([ask!.top, ask!.bottom]).toEqual([bounds!.top, bounds!.bottom])
  expect(ask!.width).toBe(ask!.height)
  await page.evaluate(() => document.documentElement.classList.add('keyboard-open'))
  await expect(bar).toBeHidden()
})

test('the Ask button beside the tabs is the default phone chat entry and Goals moves to More', async ({ page }) => {
  await openShell(page, '/home', { viewport: PHONE })
  const bar = tabBar(page)
  await expect(bar.getByRole('button')).toHaveText(['Home', 'Courses', 'Live', 'More'])
  await expect(page.getByTestId('chat-fab')).toHaveCount(0)
  const ask = page.getByRole('button', { name: 'Ask', exact: true })
  expect((await box(ask))!.height).toBeGreaterThanOrEqual(44)
  await ask.click()
  await expect(page.getByRole('button', { name: 'Close chat' })).toBeVisible()

  await openShell(page, '/more', { viewport: PHONE })
  await expect(page.getByTestId('more-card-goals')).toBeVisible()
})

test('the Ask button is beside the Learn bar only; the Teach bar starts with Learn and gets the floating button', async ({ page }) => {
  await openShell(page, '/instructor', { viewport: PHONE, instructor: true })
  await expect(page.getByTestId('mobile-tab-ask')).toHaveCount(0)
  await expect(tabBar(page).getByTestId('mobile-tab-more')).toBeVisible()
  // The way back to Learn comes first, then three places and More.
  await expect(tabBar(page).getByRole('button')).toHaveText(['Learn', 'Dashboard', 'Courses', 'Inbox', 'More'])
  const fab = page.getByTestId('chat-fab')
  await expect(fab).toBeVisible()
  await fab.click()
  await expect(page.getByRole('button', { name: 'Close chat' })).toBeVisible()
})

test('chat inside search shows a search-or-ask field that can open chat', async ({ page }) => {
  await openShell(page, '/home', { viewport: PHONE, chatEntry: 'search' })
  await expect(page.getByTestId('mobile-tab-ask')).toHaveCount(0)
  await expect(tabBar(page).getByRole('button')).toHaveText(['Home', 'Courses', 'Goals', 'Live', 'More'])
  const field = page.getByTestId('phone-search-ask')
  await expect(field).toHaveText('Search or ask anything')
  await field.click()
  await page.getByRole('combobox').fill('what is a stable sort')
  const ask = page.getByTestId('omni-ask')
  await expect(ask).toHaveText('Ask “what is a stable sort”')
  await ask.click()
  await expect(page.getByTestId('omni-ask')).toHaveCount(0)
  await expect(page.getByRole('button', { name: 'Close chat' })).toBeVisible()
  await expect(page.locator('textarea').last()).toHaveValue('what is a stable sort')

  // Away from a tab's root page the field gives way to the usual search icon.
  await navigateShell(page, '/courses/course-sorting')
  await expect(page.getByTestId('phone-search-ask')).toHaveCount(0)
})

test('a floating button or no chat entry at all can be chosen', async ({ page }) => {
  await openShell(page, '/home', { viewport: PHONE, chatEntry: 'floating' })
  await expect(page.getByTestId('chat-fab')).toBeVisible()
  await expect(page.getByTestId('mobile-tab-ask')).toHaveCount(0)

  await openShell(page, '/home', { viewport: PHONE, chatEntry: 'hidden' })
  await expect(page.getByTestId('chat-fab')).toHaveCount(0)
  await expect(page.getByTestId('mobile-tab-ask')).toHaveCount(0)
  await expect(page.getByTestId('phone-search-ask')).toHaveCount(0)

  // Hidden never takes the lesson player's own chat button.
  await openShell(page, '/learn/course-sorting', { viewport: PHONE, chatEntry: 'hidden' })
  const playerChat = page.getByRole('button', { name: 'Open chat', exact: true })
  await expect(playerChat).toBeVisible()
  await playerChat.click()
  await expect(page.getByRole('button', { name: 'Close chat' })).toBeVisible()

  // Hidden also hides the desktop chat button.
  await openShell(page, '/home', { viewport: DESKTOP, chatEntry: 'hidden' })
  await expect(page.getByTestId('topbar-chat')).toHaveCount(0)
  await openShell(page, '/home', { viewport: DESKTOP })
  await expect(page.getByTestId('topbar-chat')).toBeVisible()
})

test('Personalization chooses the progress colour under Home and the phone chat entry under Navigation', async ({ page }) => {
  await openShell(page, '/settings/personalization', { viewport: PHONE, theme: 'dark', started: true })
  const topics = page.getByRole('tablist', { name: 'Personalization' })
  await topics.getByRole('tab', { name: 'Navigation' }).click()
  await expect(page.getByTestId('appearance-chat-entry-tab')).toBeChecked()
  await pickOption(page.getByTestId('appearance-chat-entry-floating'))
  await expect(page.getByTestId('mobile-tab-ask')).toHaveCount(0)
  await expect(page.getByTestId('chat-fab')).toBeVisible()

  await topics.getByRole('tab', { name: 'Home' }).click()
  await expect(page.getByTestId('appearance-progress-gold')).toBeChecked()
  await pickOption(page.getByTestId('appearance-progress-accent'))
  await navigateShell(page, '/home')
  await expect(cards(page, 'home-courses-list').first().getByTestId('cover-progress')).toHaveClass(/cover-bar--accent/)
})

for (const [platform, width] of [['ios', 390], ['android', 320]] as const) {
  test(`Home sections lead to their own Learn catalogues on ${platform}`, async ({ page }) => {
    await openShell(page, '/home', { viewport: { width, height: 800 }, extra: `&platform=${platform}&resume`, motion: 'off' })
    for (const section of ['courses', 'tutorials']) {
      await page.getByTestId(`home-open-${section}`).click()
      await expect(page.locator(`#learn-tab-${section}`)).toHaveAttribute('aria-selected', 'true')
      await expect(page.getByTestId('mobile-tab-learn')).toHaveAttribute('aria-current', 'page')
      await expect(appTopBar(page).getByRole('heading', { name: 'Courses', exact: true })).toBeVisible()
      await page.getByTestId('mobile-tab-home').click()
    }
  })
}

for (const [platform, width, theme] of [['ios', 390, 'light'], ['android', 360, 'dark']] as const) {
  test(`learner journey keeps context across all five phone controls on ${platform}`, async ({ page }, info) => {
    await openShell(page, '/home', {
      viewport: { width, height: 820 }, theme, covers: true, started: true, motion: 'off',
      extra: `&platform=${platform}&resume`,
    })
    const tab = (id: string) => page.getByTestId(`mobile-tab-${id}`)
    const capture = async (id: string, title = id) => {
      await expect(appTopBar(page).getByRole('heading', { level: 1 })).toHaveText(new RegExp(`^${title}$`, 'i'))
      await expect(tab(id)).toHaveAttribute('aria-current', 'page')
      await expect(tabBar(page).locator('[aria-current="page"]')).toHaveCount(1)
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(width)
      await page.screenshot({ path: info.outputPath(`${platform}-${id}.png`) })
    }
    await expect(page.getByTestId('home-resume')).toBeVisible()
    await capture('home')
    await tab('learn').click()
    await expect(page.getByTestId('learn-resume')).toBeVisible()
    await capture('learn', 'courses')
    await page.locator('#learn-tab-tutorials').click()
    await tab('ask').click()
    const close = page.getByRole('button', { name: 'Close chat' })
    await expect(close).toBeVisible()
    await page.screenshot({ path: info.outputPath(`${platform}-ask.png`) })
    await close.click()
    await expect(page.locator('#learn-tab-tutorials')).toHaveAttribute('aria-selected', 'true')
    await tab('live').click()
    await expect(page.getByTestId('live-join-class')).toBeVisible()
    await capture('live')
    await tab('more').click()
    await expect(page.getByTestId('more-find')).toBeVisible()
    await capture('more')
    await tab('learn').click()
    await expect(page.locator('#learn-tab-tutorials')).toHaveAttribute('aria-selected', 'true')
  })
}

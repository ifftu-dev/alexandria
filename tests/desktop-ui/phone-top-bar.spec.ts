import { expect, test, type Locator } from '@playwright/test'
import { PHONES, PHONE_DOCK_HEIGHT, THEMES, appTopBar, box, chromeAround, navigateShell, openShell } from './appShellHelpers'

for (const viewport of PHONES) {
  for (const theme of THEMES) {
    test(`phone navigation titles and touch targets (${viewport.width}, ${theme})`, async ({ page }) => {
      await openShell(page, '/home', { viewport, theme })
      const bar = appTopBar(page)
      const header = (await box(bar))!
      const heading = bar.getByRole('heading', { name: 'Home', exact: true })
      // The title text and avatar artwork line up with the content gutters.
      // The whole account button stays tappable, including the transparent inset.
      const titleStart = await heading.evaluate(el =>
        el.getBoundingClientRect().left + parseFloat(getComputedStyle(el).paddingInlineStart),
      )
      const avatar = bar.getByRole('button', { name: /Account menu/ }).locator('.profile-avatar')
      const artwork = (await box(avatar))!
      expect(titleStart - header.left).toBeGreaterThanOrEqual(16)
      expect(header.right - artwork.right).toBeCloseTo(titleStart - header.left, 0)
      expect(header.bottom - artwork.bottom).toBeGreaterThanOrEqual(7)
      expect(artwork.top - header.top).toBeGreaterThanOrEqual(7)
      await expect(bar.getByRole('button', { name: 'Open search' })).toHaveCSS('background-color', 'rgba(0, 0, 0, 0)')
      // Tab roots carry no Back; Skill Graph, and Goals while the raised Ask
      // tab holds its place, sit behind More, so they read as deep pages.
      for (const [path, title, deep] of [
        ['/home', 'Home', false], ['/goals', 'Your Goals', true], ['/tutoring', 'Tutoring', true],
        ['/classrooms', 'Classes', true], ['/more', 'More', false],
        ['/skills', 'Skills', true], ['/courses/course-sorting', 'Sorting algorithms', true],
      ] as const) {
        await navigateShell(page, path)
        await expect(bar.getByRole('button', { name: 'Go back' })).toHaveCount(deep ? 1 : 0)
        await expect(bar.getByRole('heading', { name: title, exact: true })).toBeVisible()
        // Workspace, search, notifications and account, after Back.
        await expect(bar.getByRole('button', { name: 'Workspace: All Learning' })).toBeVisible()
        const controls = bar.getByRole('button')
        await expect(controls).toHaveCount(deep ? 5 : 4)
        expect((await box(bar))!.height).toBe(48)
        for (const control of await controls.all()) {
          const bounds = (await box(control))!
          expect(bounds.width).toBeGreaterThanOrEqual(44)
          expect(bounds.height).toBeGreaterThanOrEqual(44)
        }
      }
      await bar.getByRole('button', { name: 'Open search' }).click()
      await expect(page.getByRole('dialog', { name: 'Search' }).getByRole('combobox', { name: 'Search' })).toBeFocused()
    })

    test(`account menu offers Forward and theme (${viewport.width}, ${theme})`, async ({ page }) => {
      await openShell(page, '/home', { viewport, theme })
      const bar = appTopBar(page)
      await navigateShell(page, '/courses/course-sorting')
      await bar.getByRole('button', { name: 'Go back' }).click()
      await expect(bar.getByRole('heading', { name: 'Home' })).toBeVisible()
      const forward = bar.getByRole('button', { name: 'Go forward' })
      const themes = bar.getByRole('group', { name: 'Theme' })
      await expect(forward).toBeHidden()
      await expect(themes).toBeHidden()
      await bar.getByRole('button', { name: /Account menu/ }).click()
      const current = theme === 'light' ? 'Light' : 'Dark'
      const next = theme === 'light' ? 'Dark' : 'Light'
      await expect(themes.getByRole('button', { name: current })).toHaveAttribute('aria-pressed', 'true')
      // Picking a theme applies it at once and leaves the menu open.
      await themes.getByRole('button', { name: next }).click()
      await expect(themes.getByRole('button', { name: next })).toHaveAttribute('aria-pressed', 'true')
      await expect(themes.getByRole('button', { name: current })).toHaveAttribute('aria-pressed', 'false')
      await expect.poll(() => page.locator('html').evaluate(el => el.classList.contains('dark'))).toBe(next === 'Dark')
      await expect(themes).toBeVisible()
      await forward.click()
      await expect(bar.getByRole('heading', { name: 'Sorting algorithms' })).toBeVisible()
    })

    test(`Settings uses the top bar for the section title and Back (${viewport.width}, ${theme})`, async ({ page }) => {
      await openShell(page, '/settings/security', { viewport, theme })
      const bar = appTopBar(page)
      await expect(bar.getByRole('heading', { name: 'Security & Privacy' })).toBeVisible()
      await expect(page.getByRole('main').getByRole('heading', { name: 'Security & Privacy' })).toBeHidden()
      const bodyChrome = await chromeAround(page, page.locator('[data-settings-body]'))
      expect(bodyChrome.top).toBeLessThanOrEqual(48)
      expect(bodyChrome.bottom).toBe(PHONE_DOCK_HEIGHT)
      await bar.getByRole('button', { name: 'Go back' }).click()
      await expect(bar.getByRole('heading', { name: 'Settings', exact: true })).toBeVisible()
      await expect(page.getByRole('searchbox')).toBeVisible()
      const list = page.getByRole('navigation', { name: 'Settings' })
      // Only the bar, the pinned search and the tab bar stay put: the hub
      // filters scroll away with the list.
      const listChrome = await chromeAround(page, page.locator('[data-settings-list]'))
      expect(listChrome.top).toBeLessThanOrEqual(116)
      expect(listChrome.bottom).toBe(PHONE_DOCK_HEIGHT)
      await list.getByRole('button', { name: /^Personalization/ }).click()
      await expect(bar.getByRole('heading', { name: 'Personalization' })).toBeFocused()
      await bar.getByRole('button', { name: 'Go back' }).click()
      await expect(bar.getByRole('heading', { name: 'Settings', exact: true })).toBeFocused()
      await navigateShell(page, '/home')
      await expect(bar.getByRole('heading', { name: 'Home' })).toBeVisible()
    })
  }
}

async function expectSingleRow(items: Locator[], width: number) {
  const rectangles = []
  for (const item of items) {
    await expect(item).toBeVisible()
    rectangles.push((await box(item))!)
  }
  for (const rect of rectangles) {
    expect(rect.left).toBeGreaterThanOrEqual(0)
    expect(rect.right).toBeLessThanOrEqual(width)
    expect(Math.abs((rect.top + rect.bottom - rectangles[0]!.top - rectangles[0]!.bottom) / 2)).toBeLessThan(1)
  }
  for (let index = 1; index < rectangles.length; index++) {
    expect(rectangles[index]!.left).toBeGreaterThanOrEqual(rectangles[index - 1]!.right)
  }
}

test('instructor mode uses avatar ring while truncated course title shares a row at default and 200% text', async ({ page }) => {
  const viewport = PHONES[1]
  await openShell(page, '/courses/course-sorting', { viewport, instructor: true })
  const bar = appTopBar(page)
  const title = bar.getByRole('heading', { name: 'Sorting algorithms' })
  const badge = bar.locator('.topbar-mode-badge')
  const [back, workspace, search, bell, avatar] = await bar.getByRole('button').all()
  await expect(badge).toBeHidden()
  await expect(avatar!).toHaveClass(/user-avatar-btn--instructor/)
  for (const size of [100, 200]) {
    await page.evaluate(size => { document.documentElement.style.fontSize = size + '%' }, size)
    await expectSingleRow([back!, title, workspace!, search!, bell!, avatar!], viewport.width)
    await expect(title).toHaveCSS('text-overflow', 'ellipsis')
    await expect(title).toHaveCSS('white-space', 'nowrap')
    if (size === 200) {
      expect(await title.evaluate(el => el.scrollWidth > el.clientWidth)).toBe(true)
      expect((await box(bar))!.height).toBeGreaterThan(48)
    }
  }
  await avatar!.click()
  await expect(bar.getByText('Instructor', { exact: true }).filter({ visible: true })).toBeVisible()
})

test('Urdu places Back at the right and the translation notice below the phone bar', async ({ page }) => {
  const viewport = PHONES[1]
  await openShell(page, '/settings/security', { viewport, locale: 'ur' })
  const bar = appTopBar(page)
  const back = bar.getByRole('button', { name: 'واپس جائیں' })
  const controls = await bar.getByRole('button').all()
  await expect(back).toBeVisible()
  await expectSingleRow([...controls].reverse(), viewport.width)
  expect((await box(back))!.right).toBeGreaterThanOrEqual(viewport.width - 8)
  const notice = page.getByRole('status').filter({ has: page.getByRole('button', { name: 'ٹھیک ہے' }) })
  await expect(notice).toBeVisible()
  expect((await box(notice))!.top).toBe((await box(bar))!.bottom)
})

test('desktop keeps Forward, theme and Alpha in the bar', async ({ page }) => {
  await openShell(page, '/home', { viewport: { width: 1280, height: 800 } })
  const bar = appTopBar(page)
  await expect(bar.getByRole('button', { name: 'Go forward' })).toBeVisible()
  await expect(bar.getByText('Alpha', { exact: true })).toBeVisible()
  await bar.getByRole('button', { name: /Current theme/ }).click()
  await expect(bar.getByRole('option', { name: 'Dark' })).toBeVisible()
})

test('phone presence dot is pinned to the avatar corner', async ({ page }) => {
  await openShell(page, '/home', { viewport: PHONES[0] })
  const account = appTopBar(page).getByRole('button', { name: /Account menu/ })
  const dot = account.getByTestId('own-presence-dot')
  await expect(dot).toBeVisible()
  const avatar = (await box(account.locator('.profile-avatar')))!
  const indicator = (await box(dot))!
  expect(indicator.right - avatar.right).toBeCloseTo(2, 0)
  expect(indicator.bottom - avatar.bottom).toBeCloseTo(2, 0)
})

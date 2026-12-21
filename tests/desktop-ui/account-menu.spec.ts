import { expect, test, type Page } from '@playwright/test'
import { PHONES, THEMES, appTopBar, box, openShell } from './appShellHelpers'

const SHOTS = process.env.ACCOUNT_MENU_SHOTS

// Located by its tour anchor so the localized runs find it too.
const accountButton = (page: Page) => appTopBar(page).locator('[data-tour="profile-menu"]')
const menu = (page: Page) => page.getByTestId('account-menu')

/** Open the menu and wait for its scale-in to finish, so boxes are final. */
async function openMenu(page: Page) {
  await accountButton(page).click()
  await expect(menu(page)).toBeVisible()
  // A scale transform shrinks the drawn box but not the layout width.
  await expect.poll(() => menu(page).evaluate((el: HTMLElement) => Math.abs(el.getBoundingClientRect().width - el.offsetWidth))).toBeLessThan(0.01)
}

async function shot(page: Page, name: string) {
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/${name}.png` })
}

async function rowNames(page: Page) {
  // The identity header comes first; the rows after it carry a label each.
  return menu(page).locator('.account-row').filter({ visible: true }).evaluateAll(rows =>
    rows.slice(1).map(row => row.querySelector('.account-label')?.textContent?.trim()),
  )
}

for (const theme of THEMES) {
  test(`desktop account menu keeps essentials first and folds the rest (${theme})`, async ({ page }, info) => {
    await openShell(page, '/home', { theme, viewport: { width: 1280, height: 800 } })
    await openMenu(page)
    expect(Math.round((await box(menu(page)))!.width)).toBe(292)
    await expect(page.getByTestId('menu-profile')).toHaveAccessibleName('Motion learner My Profile')
    // The theme and Forward stay in the bar on desktop.
    await expect(menu(page).getByRole('group', { name: 'Theme' })).toBeHidden()
    await expect(appTopBar(page).getByRole('button', { name: /Current theme/ })).toBeVisible()
    const more = menu(page).getByRole('button', { name: 'More tools' })
    await expect(more).toHaveAttribute('aria-expanded', 'false')
    expect(await rowNames(page)).toEqual(['Activity log', 'Settings', 'Help and safety', 'More tools', 'Lock & switch user'])
    await expect(menu(page).getByTestId('menu-lock-switch')).toContainText(/U$/)
    await shot(page, `desktop-${theme}-${info.project.name}`)

    await more.click()
    await expect(more).toHaveAttribute('aria-expanded', 'true')
    // The shell fixture has no unlocked profile record, so the guided tour
    // (offered to every profile but a local child) is checked in guided-tour.spec.
    expect(await rowNames(page)).toEqual([
      'Activity log', 'Settings', 'Help and safety', 'More tools',
      'Interviews', 'My Reputation', 'Sponsor', 'Sentinel', 'Enter diagnostics',
      'Lock & switch user',
    ])
    await shot(page, `desktop-${theme}-more-${info.project.name}`)

    // Escape closes and hands focus back; the fold starts closed on every open.
    await page.keyboard.press('Escape')
    await expect(menu(page)).toHaveCount(0)
    await expect(accountButton(page)).toBeFocused()
    await accountButton(page).click()
    await expect(menu(page).getByRole('button', { name: 'More tools' })).toHaveAttribute('aria-expanded', 'false')
    await page.mouse.click(640, 500)
    await expect(menu(page)).toHaveCount(0)
  })
}

test('the identity header opens My Profile', async ({ page }) => {
  await openShell(page, '/home', { viewport: { width: 1280, height: 800 } })
  await accountButton(page).click()
  await page.getByTestId('menu-profile').click()
  await expect(page).toHaveURL(/#\/profile$/)
})

test('keyboard reaches every row in order', async ({ page }) => {
  await openShell(page, '/home', { viewport: { width: 1280, height: 800 } })
  await accountButton(page).focus()
  await page.keyboard.press('Enter')
  await expect(menu(page)).toBeVisible()
  await page.keyboard.press('Tab')
  await expect(page.getByTestId('menu-profile')).toBeFocused()
  const order: string[] = []
  for (let i = 0; i < 4; i++) {
    await page.keyboard.press('Tab')
    order.push(await page.evaluate(() => document.activeElement?.textContent?.trim() ?? ''))
  }
  expect(order).toEqual(['Activity log', 'Settings', 'Help and safety', 'More tools+'])
  const more = menu(page).getByRole('button', { name: 'More tools' })
  await expect(more).toBeFocused()
  await page.keyboard.press('Enter')
  await expect(more).toHaveAttribute('aria-expanded', 'true')
  await page.keyboard.press('Tab')
  await expect(menu(page).getByRole('button', { name: 'Interviews' })).toBeFocused()
})

for (const viewport of PHONES) {
  for (const theme of THEMES) {
    test(`phone account menu (${viewport.width}, ${theme})`, async ({ page }, info) => {
      await openShell(page, '/instructor', { theme, viewport, instructor: true })
      await openMenu(page)
      const m = menu(page)
      const bounds = (await box(m))!
      expect(bounds.width).toBeLessThanOrEqual(330)
      expect(bounds.left).toBeGreaterThanOrEqual(8)
      await expect(m.getByRole('radiogroup', { name: /mode/i })).toBeVisible()
      const themes = m.getByRole('group', { name: 'Theme' })
      for (const name of ['Light', 'Dark', 'System']) {
        const button = themes.getByRole('button', { name })
        const b = (await box(button))!
        expect(b.width).toBeGreaterThanOrEqual(44)
        expect(b.height).toBeGreaterThanOrEqual(44)
      }
      // Theme sits at the start, Forward at the end of the same row.
      const group = (await box(themes))!
      const forward = (await box(m.getByRole('button', { name: 'Go forward' })))!
      expect(group.left - bounds.left).toBeLessThan(16)
      expect(bounds.right - forward.right).toBeLessThan(16)
      expect(Math.abs(forward.top + forward.height / 2 - (group.top + group.height / 2))).toBeLessThan(2)
      for (const row of await m.locator('.account-row').filter({ visible: true }).all()) {
        expect((await box(row))!.height).toBeGreaterThanOrEqual(44)
      }
      await shot(page, `phone-${viewport.width}-${theme}-${info.project.name}`)
      await m.getByRole('button', { name: 'More tools' }).click()
      await shot(page, `phone-${viewport.width}-${theme}-more-${info.project.name}`)
      expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBe(0)
    })
  }
}

test('landscape phone scrolls the open menu inside the window', async ({ page }, info) => {
  await openShell(page, '/home', { viewport: { width: 740, height: 360 } })
  await openMenu(page)
  await menu(page).getByRole('button', { name: 'More tools' }).click()
  const m = menu(page)
  const bounds = (await box(m))!
  expect(bounds.bottom).toBeLessThanOrEqual(360)
  expect(await m.evaluate(el => el.scrollHeight > el.clientHeight)).toBe(true)
  const lock = m.getByTestId('menu-lock-switch')
  await lock.scrollIntoViewIfNeeded()
  await expect(lock).toBeInViewport()
  await shot(page, `phone-landscape-${info.project.name}`)
})

for (const locale of ['mr', 'ur'] as const) {
  test(`long and right-to-left translations stay inside the menu (${locale})`, async ({ page }, info) => {
    await openShell(page, '/home', { locale, viewport: PHONES[1] })
    await openMenu(page)
    const m = menu(page)
    await m.getByTestId('menu-more-tools').click()
    const bounds = (await box(m))!
    for (const label of await m.locator('.account-label').filter({ visible: true }).all()) {
      const b = (await box(label))!
      expect(b.left).toBeGreaterThanOrEqual(bounds.left)
      expect(b.right).toBeLessThanOrEqual(bounds.right + 0.5)
    }
    await expect(m).not.toContainText('nav.')
    expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBe(0)
    await shot(page, `phone-${locale}-${info.project.name}`)
  })
}

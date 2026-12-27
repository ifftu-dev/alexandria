import { expect, test, type Page } from '@playwright/test'
import { navigateShell, openShell } from './appShellHelpers'

// After onboarding: the onboarding goals and skills sections, reused on Goals
// (Edit goals, Update what you know), Home's add-goal entry and the skills
// import page. Goals and the baseline change independently; held skills are
// never claimed twice.

const sizes = [
  { name: 'desktop', width: 1280, height: 800 },
  { name: 'phone', width: 360, height: 780 },
] as const

async function claims(page: Page) {
  return page.evaluate(() => (window as unknown as { goalSetupFixture: { calls: Record<string, unknown>[] } }).goalSetupFixture.calls)
}

async function noSidewaysScroll(page: Page, width: number) {
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width)
}

for (const size of sizes) {
  test.describe(`goal setup at ${size.name}`, () => {
    test.use({ hasTouch: size.name === 'phone' })

    test('a returning learner edits goals without touching what they know', async ({ page }) => {
      await openShell(page, '/goals', { viewport: size, extra: '&goalSetup=returning' })
      await expect(page.locator('[data-goal-card]')).toHaveCount(2)
      await page.getByTestId('add-goal').click()
      const edit = page.getByRole('dialog', { name: 'Edit goals' })
      await expect(edit.getByText('2 chosen')).toBeVisible()
      await expect(edit.getByRole('button', { name: 'Remove Algorithms foundations from your goals' })).toBeVisible()
      await expect(edit.getByRole('button', { name: 'Choose a badge for Recursive thinking' })).toBeVisible()
      await expect(edit.getByRole('group', { name: 'Goal type' }).getByRole('button', { name: 'Jobs' })).toBeVisible()
      await expect(edit.getByRole('button', { name: /job description/ })).toBeVisible()

      await edit.getByRole('searchbox').fill('olymp')
      await edit.getByRole('button', { name: 'Add Maths olympiad to your goals' }).click()
      await expect(edit.getByRole('button', { name: 'Remove Maths olympiad from your goals' })).toBeVisible()
      await edit.getByRole('searchbox').fill('')
      await edit.getByRole('button', { name: 'Remove Recursive thinking from your goals' }).click()
      await expect(edit.getByText('2 chosen')).toBeVisible()
      await noSidewaysScroll(page, size.width)
      await edit.getByTestId('add-goal-done').click()
      await expect(edit).toBeHidden()

      const cards = page.locator('[data-goal-card]')
      await expect(cards).toHaveCount(2)
      await expect(cards.filter({ hasText: 'Maths olympiad' })).toBeVisible()
      await expect(cards.filter({ hasText: 'Recursive thinking' })).toHaveCount(0)
      expect(await claims(page)).toEqual([])
    })

    test('a returning learner updates what they know without adding a goal', async ({ page }) => {
      await openShell(page, '/goals', { viewport: size, extra: '&goalSetup=returning' })
      await page.getByTestId('update-known').click()
      const known = page.getByRole('dialog', { name: 'Update what you know' })
      await expect(known.getByRole('heading', { name: 'What you already know' })).toBeVisible()
      await expect(known.getByRole('button', { name: 'Choose file' })).toBeVisible()
      await known.getByRole('button', { name: 'Or pick skills yourself' }).click()
      await expect(known.getByText('Suggested from your goals')).toBeVisible()
      const held = known.getByRole('button', { name: 'Sorting, already in your skills' })
      await expect(held).toBeDisabled()
      const save = known.getByTestId('update-known-save')
      await expect(save).toBeDisabled()
      await known.getByRole('searchbox').fill('search')
      await known.getByRole('button', { name: 'Searching' }).click()
      await expect(save).toHaveText('Claim 1 skill')
      await noSidewaysScroll(page, size.width)
      await save.click()
      await expect(known).toBeHidden()
      await expect(page.getByRole('status').filter({ hasText: 'Added 1 skill' })).toBeVisible()
      expect(await claims(page)).toEqual([{ skillIds: ['skill-searching'], docType: 'self_declared', contentHash: null }])
      await expect(page.locator('[data-goal-card]')).toHaveCount(2)

      // Claimed skills read as held next time; nothing is claimed twice.
      await page.getByTestId('update-known').click()
      await known.getByRole('button', { name: 'Or pick skills yourself' }).click()
      await known.getByRole('searchbox').fill('search')
      await expect(known.getByRole('button', { name: 'Searching, already in your skills' })).toBeDisabled()
      await known.getByRole('button', { name: 'Cancel' }).click()
      await expect(known).toBeHidden()
      expect(await claims(page)).toHaveLength(1)
    })

    test('an under-13 learner gets the young goals and skills after onboarding', async ({ page }) => {
      await openShell(page, '/goals', { viewport: size, extra: '&goalSetup=child' })
      await page.getByTestId('add-goal').click()
      const edit = page.getByRole('dialog', { name: 'Edit goals' })
      await expect(edit.getByRole('heading', { name: 'What you want to learn' })).toBeVisible()
      const filters = edit.getByRole('group', { name: 'Goal type' })
      await expect(filters.getByRole('button', { name: 'School' })).toBeVisible()
      await expect(filters.getByRole('button', { name: 'Jobs' })).toHaveCount(0)
      await expect(edit.getByRole('button', { name: /job description/ })).toHaveCount(0)
      await edit.getByRole('searchbox').fill('engineer')
      await expect(edit.getByText('Nothing matches “engineer”.')).toBeVisible()
      await edit.getByTestId('add-goal-done').click()

      await page.getByTestId('update-known').click()
      const known = page.getByRole('dialog', { name: 'Update what you know' })
      await expect(known.getByRole('heading', { name: "What you're good at" })).toBeVisible()
      await expect(known.getByText('Tap what you can already do')).toBeVisible()
      await expect(known.getByRole('button', { name: 'Add a report card or certificate instead' })).toBeVisible()
      await noSidewaysScroll(page, size.width)
    })
  })
}

test('Home adds a goal through the same goals section', async ({ page }) => {
  await openShell(page, '/home', { extra: '&goalSetup=returning' })
  await page.getByTestId('home-widget-upcoming_deadlines').getByRole('button', { name: 'Add a goal' }).click()
  const edit = page.getByRole('dialog', { name: 'Edit goals' })
  await expect(edit.getByRole('heading', { name: 'Your goals' })).toBeVisible()
  await edit.getByRole('searchbox').fill('data')
  await edit.getByRole('button', { name: 'Add Data engineer to your goals' }).click()
  await edit.getByTestId('add-goal-done').click()
  await expect(page.locator('[data-goal-card]').filter({ hasText: 'Data engineer' })).toBeVisible()
})

test('goals are edited from the keyboard', async ({ page }) => {
  await openShell(page, '/goals', { extra: '&goalSetup=returning' })
  await page.getByTestId('add-goal').focus()
  await page.keyboard.press('Enter')
  const edit = page.getByRole('dialog', { name: 'Edit goals' })
  const search = edit.getByRole('searchbox')
  await search.focus()
  await page.keyboard.type('data')
  await page.keyboard.press('Tab')
  for (let i = 0; i < 8 && !(await edit.getByRole('button', { name: 'Add Data engineer to your goals' }).evaluate((el) => el === document.activeElement)); i++) {
    await page.keyboard.press('Tab')
  }
  await expect(edit.getByRole('button', { name: 'Add Data engineer to your goals' })).toBeFocused()
  await page.keyboard.press('Enter')
  await expect(edit.getByRole('button', { name: 'Remove Data engineer from your goals' })).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(edit).toBeHidden()
  await expect(page.locator('[data-goal-card]').filter({ hasText: 'Data engineer' })).toBeVisible()
})

test('the sections read right to left in Urdu on a phone', async ({ page }) => {
  await openShell(page, '/goals', { viewport: { width: 360, height: 780 }, locale: 'ur', extra: '&goalSetup=returning' })
  await expect(page.locator('html')).toHaveAttribute('dir', 'rtl')
  await page.getByTestId('add-goal').click()
  const section = page.locator('[data-goals-section]')
  await expect(section).toBeVisible()
  const search = await section.locator('.ogs-search').boundingBox()
  const icon = await section.locator('.ogs-search svg').boundingBox()
  // The search icon leads, so it sits on the right.
  expect(icon!.x).toBeGreaterThan(search!.x + search!.width / 2)
  await noSidewaysScroll(page, 360)
  await page.getByTestId('add-goal-done').click()
  await page.getByTestId('update-known').click()
  await expect(page.locator('[data-known-skills-section]')).toBeVisible()
  await noSidewaysScroll(page, 360)
})

test('the skills import page claims picked skills with the same section', async ({ page }) => {
  await openShell(page, '/skills/import', { extra: '&goalSetup=returning' })
  await expect(page.getByRole('heading', { name: 'Add your skills' })).toBeVisible()
  const known = page.locator('[data-known-skills-section]')
  await known.getByRole('button', { name: 'Or pick skills yourself' }).click()
  await known.getByRole('searchbox').fill('rec')
  await known.getByRole('button', { name: 'Recursion', exact: true }).click()
  await page.getByTestId('known-skills-save').click()
  await expect(page.getByText('Skills added')).toBeVisible()
  expect(await claims(page)).toEqual([{ skillIds: ['skill-recursion'], docType: 'self_declared', contentHash: null }])
  await navigateShell(page, '/goals')
  await expect(page.locator('[data-goal-card]')).toHaveCount(2)
})

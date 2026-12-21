import { expect, test, type Locator } from '@playwright/test'
import { navigateShell, openShell } from './appShellHelpers'

const badge = (scope: Locator) => scope.locator('[data-goal-badge]')
const artwork = (scope: Locator) => badge(scope).locator('clipPath path').getAttribute('d')

for (const viewport of [{ width: 1280, height: 800 }, { width: 360, height: 780 }]) {
  test.describe(`goal badge at ${viewport.width}px`, () => {
    const phone = viewport.width < 400
    test.use({ hasTouch: phone })

    test('offers all families and preserves a choice through shuffle, cancel and reload', async ({ page }) => {
      await openShell(page, '/goals', { viewport, persistSettings: true })
      const goal = page.locator('[data-goal-card]').filter({ hasText: 'Algorithms foundations' })
      const other = page.locator('[data-goal-card]').filter({ hasText: 'Recursive thinking' })
      const original = await artwork(goal)
      const otherOriginal = await artwork(other)
      const pathButton = goal.getByRole('button', { name: /View path/ })
      if (phone) await pathButton.tap()
      else await pathButton.press('Enter')
      const open = goal.getByRole('button', { name: 'Choose goal badge' })
      await open.click()
      const picker = page.getByRole('dialog', { name: 'Choose goal badge' })
      for (const family of ['Shield', 'Pennant', 'Star crest']) {
        await expect(picker.getByRole('group', { name: family, exact: true }).getByRole('button')).toHaveCount(3)
      }
      const preview = picker.getByTestId('goal-badge-preview')
      const pennant = picker.getByRole('button', { name: 'Pennant variant 2' })
      if (phone) await pennant.tap()
      else await pennant.press('Space')
      await expect(pennant).toHaveAttribute('aria-pressed', 'true')
      const chosen = await artwork(preview)
      const palette = await badge(preview).locator('g > path').first().getAttribute('fill')
      await picker.getByRole('button', { name: 'Shuffle' }).click()
      await expect(badge(preview)).toHaveAttribute('data-goal-badge', 'pennant')
      expect(await artwork(preview)).toBe(chosen)
      expect(await badge(preview).locator('g > path').first().getAttribute('fill')).toBe(palette)
      await expect(pennant).toHaveAttribute('aria-pressed', 'false')
      await picker.getByRole('button', { name: 'Cancel' }).click()
      await expect(picker).toBeHidden()
      expect(await artwork(goal)).toBe(original)

      await open.click()
      const crest = picker.getByRole('button', { name: 'Star crest variant 1' })
      await crest.click()
      const saved = await artwork(preview)
      await picker.getByRole('button', { name: 'Save', exact: true }).click()
      await expect(picker).toBeHidden()
      await expect(badge(goal)).toHaveAttribute('data-goal-badge', 'star')
      expect(await artwork(goal)).toBe(saved)
      expect(await artwork(other)).toBe(otherOriginal)

      await openShell(page, '/goals', { viewport, persistSettings: true })
      expect(await artwork(goal)).toBe(saved)
      await navigateShell(page, '/home')
      const homeGoal = page.getByRole('button', { name: /Algorithms foundations/ })
      expect(await artwork(homeGoal)).toBe(saved)
      await homeGoal.click()
      await expect(page.getByRole('dialog', { name: 'Algorithms foundations' })).toBeVisible()
      await page.getByRole('button', { name: 'Choose goal badge' }).click()
      await expect(badge(preview)).toHaveAttribute('data-goal-badge', 'star')
      await page.keyboard.press('Escape')
      await expect(picker).toBeHidden()
      await expect(page.getByRole('dialog', { name: 'Algorithms foundations' })).toBeVisible()
    })
  })
}

test('can choose a badge immediately after setting a new goal', async ({ page }) => {
  await openShell(page, '/goals')
  await page.getByTestId('add-goal').click()
  const add = page.getByRole('dialog', { name: 'Add a goal' })
  await add.getByRole('combobox').selectOption('data-engineer')
  await add.getByRole('button', { name: 'Set as goal' }).click()
  const skills = page.getByRole('dialog', { name: 'Add or change your skills' })
  await skills.getByRole('button', { name: 'Choose goal badge' }).click()
  const picker = page.getByRole('dialog', { name: 'Choose goal badge' })
  await picker.getByRole('button', { name: 'Shield variant 1' }).click()
  const saved = await artwork(picker.getByTestId('goal-badge-preview'))
  await picker.getByRole('button', { name: 'Save', exact: true }).click()
  await skills.getByTestId('add-goal-done').click()
  const goal = page.locator('[data-goal-card]').filter({ hasText: 'Data engineer' })
  expect(await artwork(goal)).toBe(saved)
})

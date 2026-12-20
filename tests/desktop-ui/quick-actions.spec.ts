import { expect, test } from '@playwright/test'
import { navigateShell, openShell } from './appShellHelpers'

for (const width of [360, 1280]) {
  test(`instructor shortcuts open the real composers, classroom and private plan at ${width}px`, async ({ page }) => {
    await openShell(page, '/instructor', { instructor: true, persistSettings: true, viewport: { width, height: 844 } })
    const quick = page.getByTestId('quick-actions')
    // Desktop opens an anchored menu; phone opens a bottom sheet.
    const launch = async (name: string) => {
      // The last sheet or dialog may still be leaving; open the next one only once it is gone.
      await expect(page.getByRole('dialog')).toHaveCount(0)
      await quick.click()
      const item = width < 768
        ? page.getByRole('dialog').getByRole('link', { name, exact: true })
        : page.getByRole('menu').getByRole('menuitem', { name, exact: true })
      await item.click()
    }
    await launch('Tutorial')
    await expect(page.getByRole('heading', { name: 'New Tutorial', exact: true }).last()).toBeVisible()
    await navigateShell(page, '/instructor')
    await launch('Classroom')
    await expect(page.getByRole('dialog', { name: 'Create Classroom' })).toBeVisible()
    await navigateShell(page, '/instructor')
    await launch('Proposal')
    await expect(page.locator('main textarea')).toHaveValue(/Proposed change/)
    await expect(page.locator('main input[type=checkbox]').first()).not.toBeChecked()
    await navigateShell(page, '/instructor')
    await launch('Tutoring session')
    const form = page.getByRole('dialog', { name: 'Plan a tutoring session' })
    await form.getByLabel('Session Title').fill('Graph lab')
    await form.getByLabel('Local date and time').fill('2001-01-01T15:00')
    await form.getByRole('button', { name: 'Save' }).click()
    await expect(form.getByRole('alert')).toHaveText('Choose a future time.')
    await form.getByLabel('Local date and time').fill('2099-01-01T15:00')
    await form.getByRole('button', { name: 'Save' }).click()
    await expect(form).toBeHidden()
    await openShell(page, '/tutoring', { instructor: true, persistSettings: true })
    const row = page.getByRole('listitem').filter({ hasText: 'Graph lab' })
    await row.getByRole('button', { name: 'Start Session' }).click()
    await expect(page.locator('#room-title')).toHaveValue('Graph lab')
  })
}

for (const [width, theme] of [[360, 'dark'], [1280, 'light']] as const) {
  test(`learner New menu leads to goals, classrooms and invite entry at ${width}px ${theme}`, async ({ page }) => {
    await openShell(page, '/home', { theme, viewport: { width, height: 800 } })
    await page.getByTestId('quick-actions').click()
    const list = width < 768 ? page.getByRole('dialog') : page.getByRole('menu')
    await expect(list.locator('a[href*="instructor"]')).toHaveCount(0)
    await expect(list.locator('a[href*="goals?add=1"]')).toBeVisible()
    await expect(list.getByText('Join a classroom', { exact: true })).toBeVisible()
    await expect(list.getByText('Explore courses')).toHaveCount(0)
    const box = (await list.boundingBox())!
    expect(box.x).toBeGreaterThanOrEqual(0)
    expect(box.x + box.width).toBeLessThanOrEqual(width)
    await list.getByRole(width < 768 ? 'link' : 'menuitem', { name: 'Join a tutoring session' }).click()
    await expect(page.getByText('Invite code', { exact: true })).toBeVisible()
  })
}

test('the New menu supports arrow keys and returns focus on Escape', async ({ page }) => {
  await openShell(page, '/home', { viewport: { width: 1280, height: 860 } })
  const quick = page.getByTestId('quick-actions')
  await quick.click()
  const items = page.getByRole('menu').getByRole('menuitem')
  await expect(items.first()).toBeFocused()
  await page.keyboard.press('ArrowDown')
  await expect(items.nth(1)).toBeFocused()
  await page.keyboard.press('End')
  await expect(items.last()).toBeFocused()
  await page.keyboard.press('Escape')
  await expect(page.getByRole('menu')).toHaveCount(0)
  await expect(quick).toBeFocused()
})

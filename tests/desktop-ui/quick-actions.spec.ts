import { expect, test } from '@playwright/test'
import { navigateShell, openShell } from './appShellHelpers'

for (const width of [360, 1280]) {
  test(`instructor shortcuts open the real composers, classroom and private plan at ${width}px`, async ({ page }) => {
    await openShell(page, '/instructor', { instructor: true, persistSettings: true, viewport: { width, height: 844 } })
    const quick = page.getByTestId('quick-actions')
    const launch = async (name: string) => {
      await quick.click()
      await page.getByRole('dialog').getByRole('link', { name, exact: true }).click()
    }
    await launch('New Tutorial')
    await expect(page.getByRole('heading', { name: 'New Tutorial', exact: true }).last()).toBeVisible()
    await navigateShell(page, '/instructor')
    await launch('Create Classroom')
    await expect(page.getByRole('dialog', { name: 'Create Classroom' })).toBeVisible()
    await navigateShell(page, '/instructor')
    await launch('Discuss a governance proposal')
    await expect(page.locator('main textarea')).toHaveValue(/Proposed change/)
    await expect(page.locator('main input[type=checkbox]').first()).not.toBeChecked()
    await navigateShell(page, '/home')
    await launch('Plan a tutoring session')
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

test('learner shortcuts lead to goals and invite entry without instructor tools', async ({ page }) => {
  await openShell(page, '/home')
  await page.getByTestId('quick-actions').click()
  const dialog = page.getByRole('dialog')
  await expect(dialog.locator('a[href*="instructor"]')).toHaveCount(0)
  await expect(dialog.locator('a[href*="goals?add=1"]')).toBeVisible()
  await dialog.getByRole('link', { name: 'Join a Tutoring Session' }).click()
  await expect(page.getByText('Invite code', { exact: true })).toBeVisible()
})

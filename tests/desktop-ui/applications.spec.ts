import { expect, test, type Page } from '@playwright/test'
import { THEMES, horizontalOverflow, openShell } from './appShellHelpers'

// Applying to an opening from its page, and the application page with a
// withdrawal pending or confirmed. Fixture: `applicationsBackend.ts`.

const PHONE = { width: 360, height: 780 }
const DESKTOP = { width: 1280, height: 800 }
const OPENING = '/opportunities/opp-founding'

async function openApply(page: Page) {
  await page.getByRole('button', { name: 'Apply', exact: true }).first().click()
  return page.getByRole('dialog')
}

for (const theme of THEMES) for (const [size, viewport] of [['desktop', DESKTOP], ['phone', PHONE]] as const) {
  test.describe(`${size} ${theme}`, () => {
    test('applying walks through questions, a choice of credentials, the employer view and the receipt', async ({ page }) => {
      await openShell(page, OPENING, { theme, viewport, opportunities: 'filled', applications: 'ready' })
      const sheet = await openApply(page)
      await expect(sheet.getByTestId('apply-questions')).toBeVisible()
      await sheet.getByLabel('Your name').fill('Asha Rao')
      await sheet.getByLabel('Email').fill('asha@example.org')
      await sheet.getByRole('button', { name: 'Next' }).click()
      // The listing's questions arrive with the draft; this one is answered already.
      const choose = sheet.getByTestId('apply-choose')
      await expect(choose).toBeVisible()
      await expect(choose.getByRole('checkbox', { checked: true })).toHaveCount(0)
      await expect(choose).toContainText('Rust systems programming')
      await choose.getByText('Rust systems programming').click()
      await sheet.getByRole('button', { name: /Preview/ }).click()
      const view = sheet.getByTestId('apply-employer-view')
      await expect(view).toContainText('asha@example.org')
      await expect(view).toContainText('Rust systems programming')
      expect(await horizontalOverflow(page)).toEqual({ outside: [], scrollers: [] })
      await sheet.getByRole('button', { name: 'Send application' }).click()
      await expect(sheet.getByTestId('apply-receipt')).toContainText('K7QF-2MXD-9RTA')
    })

    test('without a backed-up recovery phrase, applying leads to the backup', async ({ page }) => {
      await openShell(page, OPENING, { theme, viewport, opportunities: 'filled', applications: 'backup' })
      const sheet = await openApply(page)
      await expect(sheet.getByTestId('apply-backup')).toBeVisible()
      await sheet.getByRole('button', { name: 'Back up now' }).click()
      await expect(page).toHaveURL(/settings(%2F|\/)security/)
    })

    test('a withdrawal shows as pending until Cloud confirms it', async ({ page }) => {
      await openShell(page, '/applications/app-founding', { theme, viewport, opportunities: 'filled', applications: 'pending' })
      await expect(page.getByTestId('withdraw-pending')).toBeVisible()
      await expect(page.getByTestId('application-state')).toHaveText('Withdrawal pending')
      await expect(page.getByTestId('application-shares')).toContainText('Stopping')
      expect(await horizontalOverflow(page)).toEqual({ outside: [], scrollers: [] })
    })
  })
}

test('a confirmed withdrawal says so and offers nothing more to withdraw', async ({ page }) => {
  await openShell(page, '/applications/app-founding', { viewport: PHONE, opportunities: 'filled', applications: 'withdrawn' })
  await expect(page.getByTestId('application-state')).toHaveText('Withdrawn')
  await expect(page.getByRole('button', { name: 'Withdraw application' })).toHaveCount(0)
})

for (const theme of THEMES) for (const [size, viewport] of [['desktop', DESKTOP], ['phone', PHONE]] as const) {
  test.describe(`${size} ${theme} after the interview`, () => {
    test('received feedback reads per skill and becomes a learning plan', async ({ page }) => {
      await openShell(page, '/applications/app-founding', { theme, viewport, opportunities: 'filled', applications: 'feedback' })
      const card = page.getByTestId('feedback-card')
      await expect(card.getByTestId('feedback-criterion')).toHaveCount(4)
      await expect(card).toContainText('Signed by Alexandria')
      expect(await horizontalOverflow(page)).toEqual({ outside: [], scrollers: [] })
      await card.getByTestId('make-plan').click()
      const sheet = page.getByRole('dialog')
      await expect(sheet.getByTestId('plan-skill')).toHaveCount(2)
      await expect(sheet).toContainText('Strengths')
      await sheet.getByTestId('plan-accept').click()
      await expect(card).toContainText('Learning plan made')
    })

    test('overdue feedback and a missed interview say so', async ({ page }) => {
      await openShell(page, '/applications/app-founding', { theme, viewport, opportunities: 'filled', applications: 'overdue' })
      await expect(page.getByTestId('feedback-card')).toHaveAttribute('data-state', 'overdue')
      await openShell(page, '/applications/app-founding', { theme, viewport, opportunities: 'filled', applications: 'noshow' })
      await page.getByTestId('report-no-show').click()
      await page.getByRole('dialog').getByRole('button', { name: 'Report' }).click()
      await expect(page.getByTestId('no-show')).toContainText('Reported on')
      expect(await horizontalOverflow(page)).toEqual({ outside: [], scrollers: [] })
    })
  })
}

test('feedback where every asked skill was met offers strengths only', async ({ page }) => {
  await openShell(page, '/applications/app-founding', { viewport: PHONE, opportunities: 'filled', applications: 'strengths' })
  await page.getByTestId('make-plan').click()
  const sheet = page.getByRole('dialog')
  await expect(sheet).toContainText('Every asked skill was met')
  await expect(sheet.getByTestId('plan-accept')).toHaveCount(0)
})

import { expect, test } from '@playwright/test'
import { childEntry, openGuardianGate, setGateStatus } from './guardian-gate-fixture'

// The gate is the learner's side of the activation tracker: it stays offline
// until the learner asks for a code, then follows the link to the end.

test('the gate makes a code only when asked, then lets the learner in once a guardian activates it, at 360 px', async ({ page }) => {
  await openGuardianGate(page)
  await expect(page.getByRole('heading', { name: 'Link a guardian to start learning' })).toBeVisible()
  await expect(page.getByRole('button', { name: 'Check activation' })).toHaveCount(0)
  await expect(page.getByText('How it works')).toHaveCount(0)
  await expect(page.getByRole('link', { name: 'Get help' })).toBeVisible()
  await expect(page.getByRole('button', { name: 'Back to profiles' })).toBeVisible()
  await expect.poll(() => page.evaluate(() => (window as unknown as { gateFixture: { calls: [string][] } }).gateFixture.calls.some(([c]) => c === 'guardian_create_invite'))).toBe(false)

  await page.getByRole('button', { name: 'Show my code' }).click()
  await expect(page.getByRole('heading', { name: 'Give this code to your guardian' })).toBeVisible()
  await expect(page.locator('code')).toHaveText('alexandria-guardian:eyJ2IjoxfQ')
  await expect(page.getByText(/Your code works until/)).toBeVisible()
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(360)

  await page.getByRole('button', { name: 'Show QR code' }).click()
  const qr = page.getByRole('dialog', { name: 'Your code' })
  await expect(qr).toBeVisible()
  await qr.getByRole('button', { name: 'Done' }).click()
  await expect(qr).toBeHidden()

  // A failed status read leaves the learner on the gate; activation lets them in.
  await setGateStatus(page, 'fail')
  await page.waitForTimeout(5500)
  await expect(page).toHaveURL(/\/guardian-gate$/)
  await setGateStatus(page, 'active')
  await expect(page).not.toHaveURL(/\/guardian-gate$/, { timeout: 8000 })
})

test('the learner compares pictures and says yes', async ({ page }) => {
  await openGuardianGate(page, { entries: [childEntry({ step: 'confirm', other_name: 'Sam', presence: 'open', offer_id: 'sam-offer', code: null, pictures: ['fox', 'moon', 'apple'] })] })
  await expect(page.getByRole('heading', { name: 'Is Sam your guardian?' })).toBeVisible()
  await expect(page.getByTestId('activation-pictures')).toHaveText(/Fox.*Moon.*Apple/)
  await expect(page.getByText('Open now')).toBeVisible()
  await page.getByRole('button', { name: 'Yes, Sam is my guardian' }).click()
  await expect(page.getByRole('heading', { name: 'Linking you with Sam…' })).toBeVisible()
})

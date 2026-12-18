import { expect, test } from '@playwright/test'
import { openGuardianGate, setGateStatus } from './guardian-gate-fixture'

// "Check activation" always answers: still waiting (with when it checked),
// a failed check, or the way into the app once a guardian has activated it.

test('Check activation says the account is still waiting, then that a check failed, at 360 px', async ({ page }) => {
  await openGuardianGate(page)
  const check = page.getByRole('button', { name: 'Check activation' })
  const result = page.getByTestId('guardian-check-result')
  await expect(result).toBeEmpty()
  // The copy speaks to the learner, not the adult.
  await expect(page.getByText('The learner reviews the adult')).toHaveCount(0)
  await expect(page.getByText("You'll see their name first")).toBeVisible()

  await check.click()
  await expect(result).toHaveAttribute('aria-live', 'polite')
  await expect(result).toContainText("Not activated yet. Your guardian hasn't linked from their device yet.")
  await expect(result).toContainText(/Last checked at \S/)
  const box = await result.boundingBox()
  expect(box!.width).toBeLessThanOrEqual(360)

  await setGateStatus(page, 'fail')
  await check.click()
  await expect(result).toHaveAttribute('aria-live', 'assertive')
  await expect(result).toHaveText("Couldn't check activation. Check your connection and try again.")

  await setGateStatus(page, 'active')
  await check.click()
  await expect(page).not.toHaveURL(/\/guardian-gate$/)
})

import { expect, test } from '@playwright/test'

const PHONE = { width: 390, height: 844 }

test('cold boot through production App.vue + router lands on /onboarding with no profiles and zero errors', async ({ page }) => {
  await page.setViewportSize(PHONE)
  const pageErrors: string[] = []
  const consoleErrors: string[] = []
  page.on('pageerror', err => pageErrors.push(String(err)))
  page.on('console', msg => {
    if (msg.type() === 'error') consoleErrors.push(msg.text())
  })

  await page.goto('/tests/desktop-ui/?screen=cold-boot&profiles=none')

  await expect.poll(() =>
    page.evaluate(() => (window as unknown as { coldBootFixture?: { name: () => string } }).coldBootFixture?.name()),
  { timeout: 15000 }).toBe('onboarding')

  // AppStartupStatus must have exited cleanly (never stalled on Initializing…).
  await expect(page.getByText('Initializing…')).toHaveCount(0)
  await expect(page.getByText('Taking longer than expected')).toHaveCount(0)
  await expect(page.locator('#app')).not.toBeEmpty()

  const invoked = await page.evaluate(
    () => (window as unknown as { coldBootFixture?: { invoked: string[] } }).coldBootFixture?.invoked ?? [],
  )
  expect(invoked).toEqual(expect.arrayContaining([
    'get_incompatible_profile_data',
    'list_profiles',
    'get_profile_cleanup_required',
    'get_active_profile_id',
  ]))
  expect(pageErrors).toEqual([])
  expect(consoleErrors).toEqual([])
})

test('cold boot through production App.vue + router lands on locked /profiles picker when a profile exists', async ({ page }) => {
  await page.setViewportSize(PHONE)
  const pageErrors: string[] = []
  const consoleErrors: string[] = []
  page.on('pageerror', err => pageErrors.push(String(err)))
  page.on('console', msg => {
    if (msg.type() === 'error') consoleErrors.push(msg.text())
  })

  await page.goto('/tests/desktop-ui/?screen=cold-boot&profiles=locked')

  await expect.poll(() =>
    page.evaluate(() => (window as unknown as { coldBootFixture?: { name: () => string } }).coldBootFixture?.name()),
  { timeout: 15000 }).toBe('profiles')

  // AppStartupStatus must exit and the locked profile picker must show Ada Lovelace.
  await expect(page.getByText('Initializing…')).toHaveCount(0)
  await expect(page.getByText('Ada Lovelace')).toBeVisible()
  expect(pageErrors).toEqual([])
  expect(consoleErrors).toEqual([])
})

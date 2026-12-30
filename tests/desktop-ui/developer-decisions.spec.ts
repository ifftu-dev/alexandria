import { expect, test } from '@playwright/test'

const settingsUrl = '/tests/desktop-ui/?screen=system-settings&path=/settings/developer'

test('Developer can switch a profile between local and configured decisions', async ({ page }) => {
  await page.goto(settingsUrl + '&developer')
  const toggle = page.getByRole('switch', { name: 'Use local decisions only' })
  await expect(toggle).toBeVisible()
  await expect(toggle).not.toBeChecked()

  const savedValue = () => page.evaluate(async () => {
    const { invoke } = (window as unknown as {
      __TAURI_INTERNALS__: { invoke: (cmd: string) => Promise<{ key: string; current_value: string }[]> }
    }).__TAURI_INTERNALS__
    return (await invoke('list_settings')).find(entry => entry.key === 'dev.local_decisions_only')?.current_value
  })

  await toggle.click()
  await expect(toggle).toBeChecked()
  expect(await savedValue()).toBe('true')
  await toggle.click()
  await expect(toggle).not.toBeChecked()
  expect(await savedValue()).toBe('false')
})

test('production settings omit the developer switch on a direct link', async ({ page }) => {
  await page.goto(settingsUrl)
  await expect(page.getByRole('heading', { name: 'Account', exact: true })).toBeVisible()
  await expect(page.getByRole('switch', { name: 'Use local decisions only' })).toHaveCount(0)
})

for (const [device, viewport] of [['desktop', { width: 1280, height: 800 }], ['phone', { width: 360, height: 780 }]] as const) {
  test(`a published alpha lists test data without other developer tools on ${device}`, async ({ page }) => {
    await page.setViewportSize(viewport)
    await page.goto('/tests/desktop-ui/?screen=system-settings&path=/settings&testData')
    // Not promoted: the default Essentials view leaves it out, Advanced has it.
    await expect(page.getByTestId('hub-tier-essentials')).toHaveAttribute('aria-pressed', 'true')
    await expect(page.locator('[data-settings-list]').getByText('Developer', { exact: true })).toHaveCount(0)
    await page.getByTestId('hub-tier-advanced').click()
    await page.locator('[data-settings-list]').getByText('Developer', { exact: true }).click()
    await expect(page.getByRole('heading', { name: 'Test data', exact: true })).toBeVisible()
    await expect(page.getByRole('button', { name: 'Seed everything' })).toBeVisible()
    for (const name of ['Example discussion', 'Example class', 'Community council (demo)']) await expect(page.getByText(name, { exact: true })).toBeVisible()
    await expect(page.getByRole('switch', { name: 'Use local decisions only' })).toHaveCount(0)
    await expect(page.getByText('Alexandria Cloud address')).toHaveCount(0)

    await page.goto('/tests/desktop-ui/?screen=system-settings&path=/settings/advanced&testData')
    await expect(page.getByText('Alexandria Cloud address').first()).toBeVisible()
  })
}

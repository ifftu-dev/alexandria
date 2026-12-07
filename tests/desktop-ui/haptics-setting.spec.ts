import { expect, test, type Page } from '@playwright/test'
import { navigateShell, openShell, PHONES, tabBar } from './appShellHelpers'

// Haptics run on iOS only (Android's plugin ignores the system Touch feedback
// setting). The switch sits under Motion in Personalization; the tab bar ticks
// through the haptics plugin.

function onPlatform(page: Page, platform: string) {
  return page.addInitScript(value => {
    Object.assign(window, { __TAURI_OS_PLUGIN_INTERNALS__: { platform: value } })
  }, platform)
}

function hapticsCalls(page: Page) {
  return page.evaluate(() => (window as unknown as { appLayoutFixture: { unexpected: string[] } }).appLayoutFixture.unexpected
    .filter(command => command.startsWith('plugin:haptics|')))
}

for (const platform of ['macos', 'windows', 'linux']) {
  test(`the haptics switch is absent from the Motion settings on ${platform}`, async ({ page }) => {
    await onPlatform(page, platform)
    await openShell(page, '/settings/personalization', { viewport: { width: 1280, height: 800 } })
    await expect(page.getByRole('group', { name: 'Motion' })).toBeVisible()
    await expect(page.getByRole('switch', { name: 'Haptics' })).toHaveCount(0)
  })
}

test('the haptics switch is absent from the Motion settings on Android, and tabs stay still', async ({ page }) => {
  await onPlatform(page, 'android')
  await openShell(page, '/settings/personalization', { viewport: PHONES[1] })
  await expect(page.getByRole('group', { name: 'Motion' })).toBeVisible()
  await expect(page.getByRole('switch', { name: 'Haptics' })).toHaveCount(0)
  await tabBar(page).getByRole('button', { name: 'Home', exact: true }).click()
  await expect(page.getByRole('group', { name: 'Motion' })).toHaveCount(0)
  expect(await hapticsCalls(page)).toEqual([])
})

test('on iOS the switch shows under Motion and silences the tab tick', async ({ page }) => {
  await onPlatform(page, 'ios')
  await openShell(page, '/settings/personalization', { viewport: PHONES[0], theme: 'dark' })
  const motion = page.getByRole('group', { name: 'Motion' })
  const haptics = motion.getByRole('switch', { name: 'Haptics' })
  await expect(haptics).toHaveAttribute('aria-checked', 'true')

  await haptics.click()
  await expect(haptics).toHaveAttribute('aria-checked', 'false')
  await tabBar(page).getByRole('button', { name: 'Home', exact: true }).click()
  await expect(page.getByRole('switch', { name: 'Haptics' })).toHaveCount(0)
  expect(await hapticsCalls(page)).toEqual([])

  await navigateShell(page, '/settings/personalization')
  await page.getByRole('switch', { name: 'Haptics' }).click()
  await expect(page.getByRole('switch', { name: 'Haptics' })).toHaveAttribute('aria-checked', 'true')
  await tabBar(page).getByRole('button', { name: 'Home', exact: true }).click()
  await expect.poll(() => hapticsCalls(page)).toEqual(['plugin:haptics|selection_feedback'])
})

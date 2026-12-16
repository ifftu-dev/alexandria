import { expect, test } from '@playwright/test'

for (const width of [390, 1200]) {
  test(`shared roles keep their reading order at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 850 })
    await page.goto('/tests/desktop-ui/?screen=family-planner')
    await expect(page.getByRole('heading', { name: '15 min this week' })).toBeVisible()
    const roles = page.locator('[data-planner-role]')
    await expect(roles.getByRole('heading')).toHaveText(['Mira', 'Theo'])
    await expect(roles.nth(0).getByRole('img', { name: 'Garden · Solid' })).toBeVisible()
    await expect(roles.nth(1).getByRole('img', { name: 'Stars · Striped' })).toBeVisible()
    const [first, second] = await roles.evaluateAll((cards) =>
      cards.map((card) => ({ x: card.getBoundingClientRect().x, y: card.getBoundingClientRect().y })),
    )
    if (width === 390) {
      expect(second!.y).toBeGreaterThan(first!.y)
      expect(second!.x).toBe(first!.x)
    } else {
      expect(second!.x).toBeGreaterThan(first!.x)
      expect(second!.y).toBe(first!.y)
    }
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width)
  })
}

for (const width of [390, 1200]) {
  test(`guardian home opens the real planner by tab and by saved preference at ${width}px`, async ({ page }) => {
    await page.setViewportSize({ width, height: 850 })
    await page.goto('/tests/desktop-ui/?screen=motion-surfaces&path=/guardian')
    await expect(page.getByRole('tab', { name: 'Notebooks' })).toHaveAttribute('aria-selected', 'true')
    const planner = page.getByRole('tab', { name: 'Week planner' })
    await planner.click()
    await expect(page.getByRole('heading', { name: '15 min this week' })).toBeVisible()
    await expect(page.locator('[data-planner-role] h4')).toHaveText(['Mira', 'Theo'])

    const preferences = page.getByRole('button', { name: 'Guardian viewing preferences' })
    await preferences.click()
    await expect(preferences).toHaveAttribute('aria-expanded', 'true')
    await page.getByLabel('Start in the week planner').check()
    await expect.poll(() => page.evaluate(async () => {
      const ipc = (window as unknown as {
        __TAURI_INTERNALS__: { invoke: (key: string) => Promise<Array<{ key: string; current_value: string }>> }
      }).__TAURI_INTERNALS__
      return (await ipc.invoke('list_settings')).find(entry => entry.key === 'guardian.start_screen')?.current_value
    })).toBe('planner')
    // Leave through the notebooks tab. A fresh mount must honour the saved setting.
    await page.getByRole('tab', { name: 'Notebooks' }).click()
    await page.getByRole('button', { name: /Asha/ }).click()
    await expect(page.locator('output')).toHaveText('/guardian/child/link-fixture')
    await page.evaluate(() => (window as unknown as { motionFixture: { navigate(path: string): Promise<void> } }).motionFixture.navigate('/guardian'))
    await expect(planner).toHaveAttribute('aria-selected', 'true')
    await expect(page.getByRole('heading', { name: '15 min this week' })).toBeVisible()
  })
}

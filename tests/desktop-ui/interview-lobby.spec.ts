import { expect, test } from '@playwright/test'
import { callRecord, DESKTOP, PHONE, SMALL_PHONE } from './callFixture'

for (const seat of ['own', 'candidate']) {
  for (const theme of ['light', 'dark']) {
    for (const viewport of [DESKTOP, PHONE, SMALL_PHONE]) {
      test(`${seat} lobby fits at ${viewport.width} in ${theme} and previews only on request`, async ({ page }) => {
        await page.setViewportSize(viewport)
        await page.goto(`/tests/desktop-ui/?screen=call&lobby=1&seat=${seat}&theme=${theme}`)
        const preview = page.getByTestId('lobby-preview')
        const action = page.getByTestId(seat === 'own' ? 'start-interview' : 'join-interview')
        await expect(action).toBeVisible({ timeout: 15_000 })
        expect((await callRecord(page)).media).toEqual([])
        const bounds = (await action.boundingBox())!
        expect(bounds.y).toBeGreaterThanOrEqual(0)
        expect(bounds.y + bounds.height).toBeLessThanOrEqual(viewport.height)
        expect(bounds.height).toBeGreaterThanOrEqual(44)
        if (viewport.width === DESKTOP.width) {
          const left = (await preview.boundingBox())!
          expect(left.x + left.width).toBeLessThanOrEqual((await page.getByTestId('lobby-details').boundingBox())!.x)
        } else {
          await page.getByRole('button', { name: 'Devices', exact: true }).click()
          const sheet = page.getByRole('dialog', { name: 'Devices' })
          await expect(sheet.getByRole('combobox')).toHaveCount(3)
          await sheet.getByRole('button', { name: 'Test sound' }).click()
          await expect.poll(async () => (await callRecord(page)).calls).toContain('tutoring_test_speaker')
          await sheet.getByRole('button', { name: 'Close' }).click()
        }
        await preview.getByRole('button', { name: 'Check camera and microphone' }).click()
        await expect(preview.locator('video')).toBeVisible()
        await expect.poll(() => page.getByTestId('lobby-meter').evaluate(e => (e as HTMLMeterElement).value)).toBeGreaterThan(0)
        expect((await callRecord(page)).forbidden).toEqual([])
      })
    }
  }
}

for (const [name, text] of [
  ['NotAllowedError', 'Access was refused'], ['NotFoundError', 'No matching camera'], ['NotReadableError', 'Another app is using'],
]) {
  test(`preview explains ${name}`, async ({ page }) => {
    await page.goto(`/tests/desktop-ui/?screen=call&lobby=1&permission=${name}`)
    await page.getByRole('button', { name: 'Check camera and microphone' }).click()
    const alert = page.getByRole('alert').filter({ hasText: text })
    await expect(alert).toBeVisible()
    if (name === 'NotAllowedError') {
      await alert.getByRole('button', { name: 'Open settings' }).click()
      expect((await callRecord(page)).calls).toContain('tutoring_open_media_settings')
      await expect(alert.getByRole('button', { name: 'Join with audio only' })).toBeVisible()
    }
  })
}

test('a missing panel seat has a way back', async ({ page }) => {
  await page.goto('/tests/desktop-ui/?screen=call&lobby=1&seat=panel&missing=1')
  await expect(page.getByText('Interview not found.')).toBeVisible()
  await page.getByRole('button', { name: 'Back', exact: true }).click()
  await expect(page.getByText('Previous page')).toBeVisible()
})

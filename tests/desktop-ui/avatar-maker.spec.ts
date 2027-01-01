import { expect, test, type Page } from '@playwright/test'

// Making a picture during setup, by keyboard and by touch, in the shapes the
// Mac, iPhone and Android windows take.
const sizes = [
  { name: 'phone', width: 360, height: 640 },
  { name: 'desktop', width: 1280, height: 800 },
] as const

async function toLook(page: Page) {
  await page.getByRole('button', { name: 'Get started', exact: true }).click()
  await page.getByRole('textbox', { name: 'Your name' }).fill('Asha Rao')
  await page.getByRole('textbox', { name: 'Day', exact: true }).fill('08')
  await page.getByRole('textbox', { name: 'Month', exact: true }).fill('03')
  await page.getByRole('textbox', { name: 'Year', exact: true }).fill('2014')
  await page.getByRole('textbox', { name: 'Username' }).fill('asha_rao')
  await page.getByRole('button', { name: 'Continue', exact: true }).click()
  await page.getByRole('button', { name: 'Skip', exact: true }).click()
}

for (const size of sizes) {
  for (const theme of ['light', 'dark'] as const) {
    test(`a character is made in the picture dialog (${size.name}, ${theme})`, async ({ page }, info) => {
      await page.setViewportSize(size)
      await page.goto(`/tests/desktop-ui/?screen=onboarding&theme=${theme}&peers=6`)
      await toLook(page)
      await info.attach('look', { body: await page.screenshot(), contentType: 'image/png' })
      await page.getByRole('button', { name: 'Personalise' }).click()
      const dialog = page.getByRole('dialog', { name: 'Your picture' })
      const use = dialog.getByRole('button', { name: 'Use picture' })
      await expect(use).toBeInViewport({ ratio: 1 })
      await dialog.getByRole('radio', { name: 'Owl' }).click()
      await dialog.getByRole('radio', { name: 'Moss' }).click()
      await dialog.getByRole('radio', { name: 'Beret' }).click()
      // The picture stays in view while the choices scroll.
      await expect(dialog.locator('[data-maker-preview]')).toBeInViewport({ ratio: 1 })
      for (const choice of await dialog.locator('.am-choice').all()) {
        const box = (await choice.boundingBox())!
        expect(Math.min(box.width, box.height)).toBeGreaterThanOrEqual(43.9)
      }
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(size.width)
      expect(await dialog.locator('[data-modal-body]').evaluate(el => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(0)
      await info.attach('maker', { body: await page.screenshot(), contentType: 'image/png' })
      await use.click()
      await expect(dialog).toBeHidden()
      await expect(page.locator('input[name="onb-picture"]:checked')).toHaveValue(/^char-v1-1-[0-7]-2-3$/)
    })
  }
}

test('the maker works from the keyboard and hands focus back', async ({ page }) => {
  await page.goto('/tests/desktop-ui/?screen=onboarding&theme=dark&peers=6')
  await toLook(page)
  const open = page.getByRole('button', { name: 'Personalise' })
  await open.focus()
  await page.keyboard.press('Enter')
  const dialog = page.getByRole('dialog', { name: 'Your picture' })
  const creature = dialog.locator('input[name$="-creature"]')
  await expect(dialog.locator('input[name$="-creature"]:checked')).toBeFocused()
  const before = Number(await dialog.locator('input[name$="-creature"]:checked').inputValue())
  // Safari stops at the ends of a radio group, so step inward.
  const step = before === 7 ? -1 : 1
  await page.keyboard.press(step === 1 ? 'ArrowRight' : 'ArrowLeft')
  await expect(creature.nth(before + step)).toBeChecked()
  const tab = dialog.getByRole('tab', { name: 'Character' })
  await tab.focus()
  await page.keyboard.press('ArrowRight')
  await expect(dialog.getByRole('tab', { name: 'Folio' })).toBeFocused()
  await expect(dialog.getByRole('radio', { name: 'Picture 1' })).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(dialog).toBeHidden()
  await expect(open).toBeFocused()
})

for (const size of sizes) {
  for (const place of [{ name: 'My Profile', path: '/profile' }, { name: 'Settings', path: '/settings/account' }]) {
    test(`a saved picture is edited from ${place.name}, past a failed save (${size.name})`, async ({ page }, info) => {
      await page.setViewportSize(size)
      await page.goto(`/tests/desktop-ui/?screen=app-layout&call=off&fresh=learner&avatar=fail-once&theme=dark&path=${place.path}`)
      const open = page.getByRole('main').getByRole('button', { name: 'Personalise' })
      if (place.path === '/profile') {
        // No action lies over the banner.
        const banner = (await page.locator('.ph-banner').boundingBox())!
        for (const name of [/^Shuffle/, 'Personalise', /Edit profile/]) {
          expect((await page.getByRole('main').getByRole('button', { name }).boundingBox())!.y).toBeGreaterThanOrEqual(banner.y + banner.height)
        }
      }
      // Safari doesn't focus a clicked button, so focus only returns after the keyboard.
      await open.press('Enter')
      const dialog = page.getByRole('dialog', { name: 'Your picture' })
      const use = dialog.getByRole('button', { name: 'Use picture' })
      await dialog.getByRole('tab', { name: 'Character' }).click()
      await dialog.getByRole('radio', { name: 'Owl' }).click()
      await use.click()
      await expect(dialog.getByRole('alert')).toBeInViewport({ ratio: 1 })
      await expect(dialog.getByRole('radio', { name: 'Owl' })).toBeChecked()
      await info.attach('failed save', { body: await page.screenshot(), contentType: 'image/png' })
      await use.click()
      await expect(dialog).toBeHidden()
      await expect(open).toBeFocused()
      await info.attach('saved', { body: await page.screenshot(), contentType: 'image/png' })
      await open.click()
      await expect(dialog.getByRole('radio', { name: 'Owl' })).toBeChecked()
      await dialog.getByRole('button', { name: 'Surprise me' }).click()
      await dialog.getByRole('button', { name: 'Cancel' }).click()
      await open.click()
      await expect(dialog.getByRole('radio', { name: 'Owl' })).toBeChecked()
      await dialog.getByRole('button', { name: 'Cancel' }).click()
      // Shuffle doesn't write over a character: it offers new artwork first.
      const shuffle = page.getByRole('main').getByRole('button', { name: /^Shuffle/ })
      await shuffle.click()
      await expect(dialog.getByRole('tab', { name: 'Folio' })).toHaveAttribute('aria-selected', 'true')
      await use.click()
      await expect(dialog).toBeHidden()
      // On Folio artwork it saves at once, as it always has.
      await shuffle.click()
      await expect(dialog).toBeHidden()
      expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(size.width)
    })
  }
}

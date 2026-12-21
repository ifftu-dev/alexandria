import { expect, test, type Page } from '@playwright/test'

const PHONE = { width: 390, height: 844 }
const DESKTOP = { width: 1440, height: 900 }

async function open(page: Page, query: string) {
  await page.goto(`/tests/desktop-ui/?screen=candidate-interviews${query}`)
}

const path = (page: Page) =>
  page.evaluate(() => (window as unknown as { candidateInterviewsFixture: { path: () => string } }).candidateInterviewsFixture.path())

async function noHorizontalScroll(page: Page) {
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)
  expect(overflow).toBeLessThanOrEqual(1)
}

for (const theme of ['light', 'dark'] as const) {
  for (const [label, viewport] of [['phone 390x844', PHONE], ['desktop 1440x900', DESKTOP]] as const) {
    test.describe(`candidate interviews, ${label} (${theme})`, () => {
      test.beforeEach(async ({ page }) => { await page.setViewportSize(viewport) })

      test('the page fits the width and the hero Join is on screen', async ({ page }) => {
        await open(page, `&theme=${theme}`)
        await expect(page.getByRole('heading', { level: 1, name: 'Interviews' })).toBeVisible()
        if (theme === 'dark') await expect(page.locator('html')).toHaveClass(/\bdark\b/)
        else await expect(page.locator('html')).not.toHaveClass(/\bdark\b/)
        const hero = page.getByTestId('next-interview')
        await expect(hero).toContainText('Site reliability engineer')
        await expect(hero).toContainText('Open now')
        const join = hero.getByRole('button', { name: 'Join interview' })
        await expect(join).toBeVisible()
        const box = (await join.boundingBox())!
        expect(box.height).toBeGreaterThanOrEqual(44)
        expect(box.x).toBeGreaterThanOrEqual(0)
        expect(box.x + box.width).toBeLessThanOrEqual(viewport.width)
        expect(box.y + box.height).toBeLessThanOrEqual(viewport.height)

        await expect(page.getByTestId('invitation-card')).toHaveCount(2)
        await expect(page.getByRole('radiogroup').first().getByRole('radio')).toHaveCount(3)
        await expect(page.getByTestId('offer-card')).toContainText('Data engineer')
        await expect(page.getByTestId('panel-seat')).toContainText('Umbrella')
        await expect(page.getByTestId('history-row').filter({ hasText: 'Initech' })).toContainText('You asked for other times')
        await noHorizontalScroll(page)

        await join.click()
        await expect(page.getByText('Interview lobby')).toBeVisible()
        expect(await path(page)).toBe('/interview-room/int-next?cloud=https://cloud.example')
      })

      test('"None of these work" asks for a note before it can be sent', async ({ page }) => {
        await open(page, `&theme=${theme}`)
        const card = page.getByTestId('invitation-card').first()
        await card.getByRole('button', { name: 'None of these work' }).click()
        const send = card.getByRole('button', { name: 'Ask for other times' })
        await expect(send).toBeDisabled()
        await card.getByLabel('Which times would work for you?').fill('Any weekday after 16:00')
        await expect(send).toBeEnabled()
        for (const button of await card.getByRole('button').all()) {
          expect((await button.boundingBox())!.height).toBeGreaterThanOrEqual(44)
        }
        await noHorizontalScroll(page)
      })

      test('the avatar menu entry opens the page', async ({ page }) => {
        await open(page, `&theme=${theme}&path=/home`)
        await expect(page.getByText('Home route')).toBeVisible()
        await page.getByRole('button', { name: /^Account menu for/ }).click()
        await page.getByRole('button', { name: 'More tools' }).click()
        await page.getByRole('button', { name: 'Interviews', exact: true }).click()
        await expect(page.getByRole('heading', { level: 1, name: 'Interviews' })).toBeVisible()
        expect(await path(page)).toBe('/my-interviews')
      })

      test('a notification opens its invitation, and an empty page says so', async ({ page }) => {
        await open(page, `&theme=${theme}&path=${encodeURIComponent('/my-interviews?invite=inv-2')}`)
        const target = page.locator('[data-invite="inv-2"]')
        await expect(target).toBeInViewport()
        await expect(target).toContainText('Platform engineer')

        await open(page, `&theme=${theme}&empty=1`)
        await expect(page.getByText('Nothing here yet')).toBeVisible()
        await noHorizontalScroll(page)
      })
    })
  }
}

test('right to left: the page mirrors and still fits a phone', async ({ page }) => {
  await page.setViewportSize(PHONE)
  await open(page, '&locale=ur')
  await expect(page.locator('html')).toHaveAttribute('dir', 'rtl')
  const hero = page.getByTestId('next-interview')
  await expect(hero).toBeVisible()
  const heroBox = (await hero.boundingBox())!
  const mark = (await hero.locator('[aria-hidden=true]').first().boundingBox())!
  // The organisation's mark sits at the logical start, the right edge.
  expect(mark.x + mark.width).toBeGreaterThan(heroBox.x + heroBox.width / 2)
  await noHorizontalScroll(page)
})

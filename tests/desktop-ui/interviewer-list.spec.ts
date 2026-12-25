import { expect, test, type Page } from '@playwright/test'

async function open(page: Page, query = '') {
  await page.goto(`/tests/desktop-ui/?screen=interviewer-list${query}`)
  await expect(page.getByRole('button', { name: 'New interview' }).first()).toBeVisible()
  // The shell's top bar names the page on a phone, so the page leaves its heading out.
  const heading = page.getByRole('heading', { level: 1, name: 'Interview assistant' })
  if (page.viewportSize()!.width < 768) await expect(heading).toHaveCount(0)
  else await expect(heading).toBeVisible()
}

for (const theme of ['light', 'dark'] as const) {
  test.describe(`interviewer list (${theme})`, () => {
    test('desktop 1440x900 fills the window, drops stat cards, segments rows and names delete', async ({ page }) => {
      await page.setViewportSize({ width: 1440, height: 900 })
      await open(page, `&theme=${theme}`)

      // No statistic cards from the legacy layout.
      await expect(page.getByText('Active plans')).toHaveCount(0)
      await expect(page.getByText('Completed locally')).toHaveCount(0)
      await expect(page.getByText('Privacy posture')).toHaveCount(0)

      // The list fills the window rather than sitting in a narrow max-w-6xl column.
      const list = page.locator('ul').first()
      await expect(list).toBeVisible()
      const listBox = await list.boundingBox()
      expect(listBox).not.toBeNull()
      expect(listBox!.width).toBeGreaterThan(1280)

      // Segments group interviews by status and switch rows.
      await expect(page.getByRole('tab', { name: /Upcoming/ })).toHaveAttribute('aria-selected', 'true')
      const rows = page.locator('[data-testid=interview-row]')
      await expect(rows).toHaveCount(2)
      await expect(rows.nth(0)).toContainText('Frontend architecture')
      await expect(rows.nth(0)).toContainText('Draft')
      await expect(rows.nth(0)).toContainText('Amina Patel')
      await expect(rows.nth(0)).toContainText('2 criteria')
      await expect(rows.nth(0).getByRole('button', { name: 'Open plan' })).toBeVisible()

      await page.getByRole('tab', { name: /In progress/ }).click()
      await expect(rows).toHaveCount(1)
      await expect(rows.nth(0)).toContainText('Product design')
      await expect(rows.nth(0).getByRole('button', { name: 'Rejoin call' })).toBeVisible()

      await page.getByRole('tab', { name: /Completed/ }).click()
      await expect(rows).toHaveCount(1)
      await expect(rows.nth(0)).toContainText('Data engineering')
      await expect(rows.nth(0)).toContainText('2 of 2 criteria covered')
      await expect(rows.nth(0).getByRole('button', { name: 'Open review' })).toBeVisible()

      // Delete button is reachable by its accessible name and removes the row on confirmation.
      await page.getByRole('tab', { name: /Upcoming/ }).click()
      const deleteButton = page.getByRole('button', { name: 'Delete Frontend architecture' })
      await expect(deleteButton).toBeVisible()
      await deleteButton.click()
      const dialog = page.getByRole('dialog', { name: 'Delete interview data?' })
      await expect(dialog).toBeVisible()
      await dialog.getByRole('button', { name: 'Delete local data' }).click()
      await expect(rows).toHaveCount(1)
      await expect(rows.nth(0)).toContainText('Backend systems')

      const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)
      expect(overflow).toBeLessThanOrEqual(1)
    })

    test('phone 390x844 puts New interview in the header, compact first row on the first screen, named delete', async ({ page }) => {
      await page.setViewportSize({ width: 390, height: 844 })
      await open(page, `&theme=${theme}`)

      await expect(page.getByText('Active plans')).toHaveCount(0)
      await expect(page.getByText('Privacy posture')).toHaveCount(0)

      // "New interview" lives inside the page header and meets the 44px touch target.
      const header = page.locator('header').first()
      const newButton = header.getByRole('button', { name: 'New interview' })
      await expect(newButton).toBeVisible()
      const headerBox = await header.boundingBox()
      const buttonBox = await newButton.boundingBox()
      expect(headerBox).not.toBeNull()
      expect(buttonBox).not.toBeNull()
      expect(buttonBox!.y).toBeGreaterThanOrEqual(headerBox!.y - 1)
      expect(buttonBox!.y + buttonBox!.height).toBeLessThanOrEqual(headerBox!.y + headerBox!.height + 1)
      expect(buttonBox!.height).toBeGreaterThanOrEqual(44)

      // First row starts well within the first screen and stays compact (two summary lines at most).
      const firstRow = page.locator('[data-testid=interview-row]').first()
      await expect(firstRow).toBeVisible()
      const rowBox = await firstRow.boundingBox()
      expect(rowBox).not.toBeNull()
      expect(rowBox!.y).toBeLessThan(844)
      expect(rowBox!.y + rowBox!.height).toBeLessThan(844)
      expect(rowBox!.height).toBeGreaterThanOrEqual(68)
      expect(rowBox!.height).toBeLessThanOrEqual(96)
      // Its whole summary shows: status, candidate, date and criteria, none cut off.
      for (const part of ['Draft', 'Amina Patel', '2 criteria']) await expect(firstRow.getByText(part)).toBeVisible()
      expect(await firstRow.locator('p, h3, p > span').evaluateAll(parts => parts.filter(el => el.scrollWidth > el.clientWidth + 1 && getComputedStyle(el).display !== 'inline').length)).toBe(0)

      // Delete button is reachable by name and meets 44x44 touch target.
      const deleteButton = page.getByRole('button', { name: 'Delete Frontend architecture' })
      await expect(deleteButton).toBeVisible()
      const deleteBox = await deleteButton.boundingBox()
      expect(deleteBox).not.toBeNull()
      expect(deleteBox!.width).toBeGreaterThanOrEqual(44)
      expect(deleteBox!.height).toBeGreaterThanOrEqual(44)

      // No horizontal overflow at 390px or 360px.
      const overflow390 = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)
      expect(overflow390).toBeLessThanOrEqual(1)

      await page.setViewportSize({ width: 360, height: 800 })
      const overflow360 = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)
      expect(overflow360).toBeLessThanOrEqual(1)
    })

    test('shows a loading skeleton before data arrives and empty state when none exist', async ({ page }) => {
      await page.setViewportSize({ width: 390, height: 844 })
      await open(page, `&theme=${theme}&empty=1&hold=1`)

      await expect(page.getByRole('status', { name: 'Loading interviews' })).toBeVisible()
      await page.evaluate(() => (window as unknown as { interviewerListFixture: { release: () => void } }).interviewerListFixture.release())
      await expect(page.getByRole('status', { name: 'Loading interviews' })).toHaveCount(0)
      await expect(page.getByText('No interviews yet')).toBeVisible()
    })
  })
}

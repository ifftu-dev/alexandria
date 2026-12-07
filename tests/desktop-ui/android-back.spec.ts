import { expect, test, type Page } from '@playwright/test'
import { openShell, PHONES } from './appShellHelpers'

interface BackFixture {
  backListenerCount(): number
  pressBack(): void
}

function listenerCount(page: Page) {
  return page.evaluate(() => (window as unknown as { appLayoutFixture: BackFixture }).appLayoutFixture.backListenerCount())
}

function pressBack(page: Page) {
  return page.evaluate(() => (window as unknown as { appLayoutFixture: BackFixture }).appLayoutFixture.pressBack())
}

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => {
    Object.assign(window, { __TAURI_OS_PLUGIN_INTERNALS__: { platform: 'android' } })
  })
})

test('Back closes only the open lesson sheet and releases the native listener', async ({ page }) => {
  await openShell(page, '/learn/course-sorting?element=reading-2', { viewport: PHONES[1], theme: 'dark' })
  const address = page.url()
  const outline = page.getByRole('button', { name: /Open chapters.*Insertion sort/ })
  const closeOutline = page.getByRole('button', { name: 'Close chapters' })
  const closeChat = page.getByRole('button', { name: 'Close chat' })
  const tutor = page.getByRole('dialog', { name: 'Lesson tutor' })
  await expect(outline).toBeVisible()
  await expect.poll(() => listenerCount(page)).toBe(0)
  for (const [open, sheet] of [
    [outline, closeOutline],
    [page.getByRole('button', { name: 'Open chat', exact: true }), closeChat],
    [page.getByRole('button', { name: 'Open lesson tutor' }), tutor],
  ] as const) {
    await open.click()
    await expect(sheet).toBeVisible()
    await expect.poll(() => listenerCount(page)).toBe(1)
    await pressBack(page)
    await expect(sheet).toBeHidden()
    await expect(page).toHaveURL(address)
    await expect.poll(() => listenerCount(page)).toBe(0)
  }
  await outline.click()
  await expect.poll(() => listenerCount(page)).toBe(1)
  await closeOutline.click()
  await expect.poll(() => listenerCount(page)).toBe(0)
})

for (const [role, path, title] of [
  ['tutor', '/tutoring/session-fixture', 'Leave the call?'],
  ['candidate', '/interview-call/session-fixture', 'Leave the call?'],
  ['interviewer', '/interviews/interview-fixture', 'End this interview?'],
  ['panelist', '/panel/interview-fixture', 'End this interview?'],
] as const) {
  test(`Back lets the ${role} stay in the call`, async ({ page }) => {
    await openShell(page, path, { viewport: PHONES[0], call: true })
    const address = page.url()
    const leave = page.getByRole('button', { name: /^(Leave|End|End interview)$/ }).last()
    await expect(leave).toBeVisible()
    await expect.poll(() => listenerCount(page)).toBe(1)
    await pressBack(page)
    const heading = page.getByRole('heading', { name: title, exact: true })
    await expect(heading).toBeVisible()
    await page.getByRole('button', { name: role === 'interviewer' || role === 'panelist' ? 'Cancel' : 'Stay', exact: true }).click()
    await expect(heading).toBeHidden()
    await expect(page).toHaveURL(address)
    await expect(leave).toBeVisible()
    await leave.click()
    await expect(heading).toBeVisible()
  })
}

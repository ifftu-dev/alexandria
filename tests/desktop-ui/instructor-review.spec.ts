import { readFile } from 'node:fs/promises'
import { expect, test, type Page } from '@playwright/test'
import { pluginBootstrap } from './contentLimits'

async function openShell(page: Page, width: number, actor: string, theme: string) {
  await page.setViewportSize({ width, height: 800 })
  await page.addInitScript(({ actor, theme }) => {
    sessionStorage.setItem('instructor-ui-fixture', actor)
    sessionStorage.setItem('fixture-theme', theme)
  }, { actor, theme })
  await page.route('**/*', route => {
    if (!route.request().isNavigationRequest()) return route.continue()
    return route.fulfill({ contentType: 'text/html', body: '<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1"><div id="app"></div><script type="module" src="/tests/desktop-ui/main.ts"></script>' })
  })
  if (actor === 'learner') return
  await page.goto('/instructor/courses')
}

for (const [width, theme] of [[320, 'dark'], [430, 'light'], [1280, 'light']] as const) {
  test(`a course TA inspects evidence and recovers the review at ${width}px in ${theme} mode`, async ({ page }) => {
    await openShell(page, width, 'ta', theme)
    await expect(page).toHaveURL(/instructor\/courses/)
    const nav = width < 640 ? page.locator('nav').filter({ has: page.getByTestId('mobile-tab-more') }) : page.locator('aside')
    if (width < 640) {
      await page.getByTestId('mobile-tab-more').click()
      await page.getByTestId('more-card-instructor-team').click()
    } else await nav.getByText('Team', { exact: true }).click()
    // On a phone the top bar names the page, so the page heading is not repeated.
    if (width < 640) await expect(page.getByRole('banner').getByRole('heading', { level: 1, name: 'Team', exact: true })).toBeVisible()
    else await expect(page.getByRole('heading', { level: 1, name: 'Teaching team' })).toBeVisible()
    await expect(page.getByRole('heading', { level: 1 })).toHaveCount(1)
    await nav.getByText('Inbox', { exact: true }).click()
    await page.getByRole('link', { name: /Claim and open/ }).click()
    await page.getByRole('button', { name: /Inspect roots.png/ }).click()
    await page.getByRole('button', { name: 'Zoom in' }).click()
    const image = page.getByRole('img', { name: 'roots.png' })
    await expect(image).toBeVisible()
    const viewer = page.getByRole('region', { name: 'Image viewport' })
    await viewer.evaluate(el => el.scrollTo(40, 0))
    await expect.poll(() => viewer.evaluate(el => el.scrollLeft)).toBe(40)
    await page.getByRole('dialog').getByRole('button', { name: 'Close', exact: true }).click()
    if (width < 640) await page.getByRole('button', { name: 'Rubric & feedback', exact: true }).click()
    await page.getByRole('combobox', { name: 'Criterion', exact: true }).selectOption('criterion-2')
    const mark = page.getByRole('combobox', { name: 'Mark', exact: true })
    await expect(mark).toHaveValue('')
    await mark.selectOption('criterion-2-meets')
    await page.getByLabel('Learner feedback').fill('Add centimetres to the scale.')
    await expect(page.getByText('Draft saved', { exact: true })).toBeVisible()
    await page.reload()
    await expect(page.getByLabel('Learner feedback')).toHaveValue('Add centimetres to the scale.')
    await expect(page.getByRole('combobox', { name: 'Criterion', exact: true })).toHaveValue('criterion-2')
    await expect(mark).toHaveValue('criterion-2-meets')
    await expect(page.getByRole('button', { name: 'Release grade' })).toHaveCount(0)
    if (width < 640) await page.getByRole('button', { name: 'Evidence', exact: true }).click()
    await page.getByRole('button', { name: /Inspect roots.png/ }).click()
    await expect(page.getByText('150%', { exact: true })).toBeVisible()
    await expect.poll(() => viewer.evaluate(el => el.scrollLeft)).toBe(40)
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width)
  })
}

test('an author can defer or reassign a submission with a missing custom viewer', async ({ page }) => {
  await openShell(page, 390, 'author', 'dark')
  await page.goto('/instructor/review/custom')
  await expect(page.getByText('Play the recorded cadence.', { exact: true })).toBeVisible()
  await expect(page.getByText('cadence.wav', { exact: false }).first()).toBeVisible()
  await expect(page.getByText('private-opaque-state')).toHaveCount(0)
  await expect(page.getByRole('button', { name: 'Release grade' })).toHaveCount(0)
  await page.getByRole('button', { name: 'Defer', exact: true }).click()
  await expect(page).toHaveURL(/instructor\/inbox/)
  await page.goto('/instructor/review/custom')
  await page.getByRole('combobox', { name: 'Assign to' }).selectOption('ta')
  await page.getByRole('button', { name: 'Reassign', exact: true }).click()
  await expect(page).toHaveURL(/instructor\/inbox/)
})

for (const action of ['Return for revision', 'Escalate to course author', 'Release grade'] as const) {
  test(`staff can record a private note and use the ${action} action on a phone`, async ({ page }) => {
    const author = action === 'Release grade'
    await openShell(page, 390, author ? 'author' : 'ta', 'dark')
    await expect(page).toHaveURL(/instructor/)
    await page.goto('/instructor/review/one?course=botany&claim=1')
    await page.getByRole('button', { name: 'Rubric & feedback', exact: true }).click()
    await page.getByLabel('Private staff note').fill('Consult the course author.')
    await page.getByRole('button', { name: 'Add staff note' }).click()
    await expect(page.getByText(/Private staff note · You.*Consult the course author/)).toBeVisible()
    await expect(page.getByLabel('Learner feedback')).toHaveValue('')
    await page.getByLabel('Learner feedback').fill('Include the units.')
    const decision = page.getByRole('button', { name: action, exact: true })
    if (action === 'Return for revision') {
      await expect(decision).toBeDisabled()
      await page.getByLabel('New revision deadline').fill('2099-12-01T12:00')
    } else if (action === 'Escalate to course author') {
      await page.getByLabel('Reason for staff').fill('Please confirm the rubric interpretation.')
    } else {
      await expect(decision).toBeDisabled()
      const mark = page.getByRole('combobox', { name: 'Mark', exact: true })
      await mark.selectOption('criterion-1-meets')
      await page.getByRole('combobox', { name: 'Criterion', exact: true }).selectOption('criterion-2')
      await mark.selectOption('criterion-2-meets')
      await expect(page.getByText('Rubric score · 100%')).toBeVisible()
    }
    await decision.click()
    await expect(page.getByText(author ? 'Decision saved by the course inbox.' : 'Saved on this device. Waiting for the course inbox.', { exact: true })).toBeVisible()
    await expect(decision).toHaveCount(0)
  })
}

test('a phone learner inspects the selected file and reloads their local receipt inside the course player', async ({ page }) => {
  await openShell(page, 390, 'learner', 'light')
  const [html, bootstrap, script] = await Promise.all([
    readFile('plugins/builtin/irl-review/ui/index.html', 'utf8'), pluginBootstrap(),
    readFile('plugins/builtin/irl-review/ui/app.js', 'utf8'),
  ])
  await page.route('http://plugin.localhost/**', route => route.request().url().endsWith('/ui/app.js')
    ? route.fulfill({ contentType: 'text/javascript', body: script })
    : route.fulfill({ contentType: 'text/html', body: html.replace('<head>', () => '<head><script>' + bootstrap + '</script>') }))
  await page.goto('/learn/course-sorting?platform=android')
  const plugin = page.frameLocator('iframe')
  await plugin.getByRole('button', { name: 'Start attempt' }).click()
  await plugin.locator('#drop').click()
  await plugin.getByText('Preview notes.txt', { exact: true }).click()
  await expect(plugin.getByText('Exactly three roots.', { exact: true })).toBeVisible()
  await plugin.getByRole('button', { name: 'Save submission' }).click()
  await expect(plugin.locator('#list')).toContainText('Saved on this device')
  await page.reload()
  await expect(plugin.locator('#list')).toContainText('notes.txt')
  await expect(plugin.locator('#list')).toContainText('Submitted · completion pending')
  await expect(plugin.locator('#list')).not.toContainText('Received by staff')
})

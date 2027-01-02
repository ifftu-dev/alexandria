import { expect, test, type Page } from '@playwright/test'

// An assessment drafted with plugins, in the real course editor: a plan of
// activities, one of them written, reviewed, edited and kept.

interface Fixture { control: { draftReply: 'valid' | 'malformed' }, called: (command: string) => { args: Record<string, unknown> }[] }
const called = (page: Page, command: string) => page.evaluate(
  name => (window as unknown as { courseEditorFixture: Fixture }).courseEditorFixture.called(name).map(call => call.args), command)
const fits = (page: Page) => page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth)

async function plan(page: Page, theme: string) {
  await page.goto(`/tests/desktop-ui/?screen=course-editor&theme=${theme}`)
  await expect(page.locator('[data-outline-element]')).toHaveCount(2, { timeout: 15000 })
  await page.locator('[data-draft-open]').click()
  const setup = page.locator('[data-draft-setup]')
  await setup.locator('[data-draft-kind]').selectOption({ label: 'Assessment with a plugin' })
  await expect(setup.locator('[data-draft-destination]')).toContainText('Sends the lesson title and text to Llama on this laptop')
  await setup.getByRole('button', { name: 'Ask for a draft' }).click()
  const panel = page.locator('[data-draft-panel]')
  await expect(panel.locator('[data-plan-suggestion]')).toHaveCount(2)
  return panel
}

for (const [width, theme] of [[1280, 'light'], [360, 'dark']] as const) {
  test(`an instructor plans, edits and keeps a coding exercise at ${width}px`, async ({ page }, info) => {
    await page.setViewportSize({ width, height: 844 })
    const panel = await plan(page, theme)
    const first = panel.locator('[data-plan-suggestion]').first()
    await expect(first).toContainText('Write Python')
    await panel.screenshot({ path: info.outputPath('plan.png') })
    expect(await fits(page)).toBe(true)
    await first.getByLabel('What it should test').fill('Count the exits with a loop.')
    await first.getByRole('button', { name: 'Write this' }).click()
    await expect(panel).toHaveAttribute('data-draft-kind', 'activity')
    expect((await called(page, 'studio_prepare_activity'))[0]).toEqual({
      courseId: 'course-induction', elementId: 'element-text', activity: 'editor-python/exercise', goal: 'Count the exits with a loop.', connectionId: 'conn-local',
    })
    await expect(panel.locator('[data-activity-checked]')).toContainText('The plugin marked the right answer as correct')
    await expect(panel).toContainText('never counts towards a credential')
    await panel.screenshot({ path: info.outputPath('activity.png') })
    expect(await fits(page)).toBe(true)

    await panel.getByRole('button', { name: 'Edit' }).click()
    await panel.getByLabel('Task').fill('Read a number and print its double.')
    await panel.getByRole('button', { name: 'Add to Tests' }).first().click()
    await panel.screenshot({ path: info.outputPath('edit.png') })
    expect(await fits(page)).toBe(true)
    await panel.getByRole('button', { name: 'Keep edits' }).click()
    await expect(page.locator('[data-outline-element]')).toHaveCount(3)
    await expect(page.locator('[data-outline-element]').nth(1)).toContainText('Count the exits')
    const kept = JSON.parse(String((await called(page, 'studio_keep_draft'))[0]?.text))
    expect(kept.content.prompt).toBe('Read a number and print its double.')
    expect(kept.content.tests).toHaveLength(2)

    await panel.getByRole('button', { name: 'Close' }).click()
    await expect(panel.locator('[data-plan-suggestion]')).toHaveCount(2)
  })
}

test('work a person marks says who marks it, and a refused draft says why', async ({ page }, info) => {
  const panel = await plan(page, 'light')
  await panel.locator('[data-plan-suggestion]').nth(1).getByRole('button', { name: 'Write this' }).click()
  await expect(panel).toContainText('You mark what learners send in.')
  await expect(panel.locator('[data-activity-checked]')).toHaveCount(0)
  await panel.screenshot({ path: info.outputPath('reviewed-work.png') })
  await panel.getByRole('button', { name: 'Close' }).click()
  await page.evaluate(() => { (window as unknown as { courseEditorFixture: Fixture }).courseEditorFixture.control.draftReply = 'malformed' })
  await panel.locator('[data-plan-suggestion]').first().getByRole('button', { name: 'Write this' }).click()
  await expect(panel.getByRole('alert')).toHaveText('The plugin’s own check refused this draft: The right answer scored 50 out of 100. It must score 100.')
  await expect(panel.getByRole('button', { name: 'Keep', exact: true })).toHaveCount(0)
})

import { expect, test, type Page } from '@playwright/test'

// The Studio draft review panel in the real course editor, over the fake
// host in `courseEditorBackend.ts`: asking for a summary of the text lesson
// shows where it goes first; the draft arrives labelled machine-made with
// Keep, Edit and Discard, by mouse and by keyboard, in light and dark, at
// desktop and phone width.

interface DraftFixture {
  control: { draftReply: 'valid' | 'malformed' }
  called: (command: string) => { command: string, args: Record<string, unknown> }[]
}

const fixture = (page: Page) => page.evaluate(() => (window as unknown as { courseEditorFixture: DraftFixture }).courseEditorFixture.control)
const called = (page: Page, command: string) =>
  page.evaluate((name) => (window as unknown as { courseEditorFixture: DraftFixture }).courseEditorFixture.called(name), command)
const malformed = (page: Page) =>
  page.evaluate(() => { (window as unknown as { courseEditorFixture: DraftFixture }).courseEditorFixture.control.draftReply = 'malformed' })

const SIZES = [
  { name: 'desktop', width: 1280, height: 800 },
  { name: 'phone', width: 390, height: 844 },
  { name: 'small phone', width: 360, height: 800 },
]

async function open(page: Page, theme = 'light') {
  await page.goto(`/tests/desktop-ui/?screen=course-editor&theme=${theme}`)
  // The editor's first load waits on a cold dev server when many specs start at once.
  await expect(page.locator('[data-outline-element]')).toHaveCount(2, { timeout: 15000 })
}

/** Opens the setup form, checks the destination, asks. */
async function ask(page: Page) {
  await page.locator('[data-draft-open]').click()
  const setup = page.locator('[data-draft-setup]')
  await expect(setup.locator('[data-draft-destination]')).toHaveText(
    'Sends the lesson title and text to Llama on this laptop (on this device, 127.0.0.1:11434).',
  )
  await setup.locator('[data-draft-connection]').selectOption({ label: 'Hosted small model' })
  await expect(setup.locator('[data-draft-destination]')).toHaveText(
    'Sends the lesson title and text to Hosted small model (hosted, api.example.com).',
  )
  expect(await called(page, 'studio_prepare_draft')).toHaveLength(0)
  await setup.locator('[data-draft-connection]').selectOption({ label: 'Llama on this laptop' })
  await setup.getByRole('button', { name: 'Ask for a draft' }).click()
  const panel = page.locator('[data-draft-panel]')
  await expect(panel).toHaveAttribute('data-status', 'review')
  return panel
}

async function noSideScroll(page: Page) {
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)
  expect(overflow).toBeLessThanOrEqual(0)
}

for (const theme of ['light', 'dark']) {
  for (const size of SIZES) {
    test(`${theme}, ${size.name}: a draft arrives labelled machine-made and Keep makes it reviewed lesson content`, async ({ page }, info) => {
      await page.setViewportSize({ width: size.width, height: size.height })
      await open(page, theme)
      const panel = await ask(page)

      const [prepared] = await called(page, 'studio_prepare_draft')
      expect(prepared?.args).toEqual({ courseId: 'course-induction', elementId: 'element-text', kind: 'summary', connectionId: 'conn-local' })
      await expect(panel.locator('[data-draft-label]')).toHaveText('Machine-made · review')
      await expect(panel.locator('[data-draft-summary]')).toHaveText('House rules keep everyone safe on the floor.')
      await expect(panel.locator('[data-draft-term] dt')).toHaveText(['PPE', 'Lockout'])
      await expect(panel.getByRole('button', { name: 'Keep', exact: true })).toBeVisible()
      await expect(panel.getByRole('button', { name: 'Edit' })).toBeVisible()
      await expect(panel.getByRole('button', { name: 'Discard' })).toBeVisible()
      await noSideScroll(page)
      await panel.screenshot({ path: info.outputPath(`draft-review-${theme}-${size.width}.png`) })

      await panel.getByRole('button', { name: 'Keep', exact: true }).click()
      await expect(panel.locator('[data-draft-label]')).toHaveText('Reviewed')
      await expect(panel).toHaveAttribute('data-status', 'applied')
      const [kept] = await called(page, 'studio_keep_draft')
      expect(JSON.parse(String(kept?.args.text))).toEqual({
        summary: 'House rules keep everyone safe on the floor.',
        key_terms: [{ term: 'PPE', definition: 'Protective equipment you wear.' }, { term: 'Lockout', definition: 'Isolating a machine before work.' }],
      })
      expect(kept?.args.labels).toEqual({ summary_heading: 'Summary', key_terms_heading: 'Key terms' })
      await noSideScroll(page)
    })
  }
}

test('by keyboard: Edit focuses the summary, Escape cancels, and Keep edits keeps the author\'s text', async ({ page }) => {
  await open(page)
  const panel = await ask(page)
  const edit = panel.getByRole('button', { name: 'Edit' })
  await edit.focus()
  await page.keyboard.press('Enter')
  const summary = panel.getByLabel('Summary')
  await expect(summary).toBeFocused()
  await page.keyboard.press('Escape')
  await expect(panel.locator('[data-draft-summary]')).toBeVisible()

  await panel.getByRole('button', { name: 'Edit' }).focus()
  await page.keyboard.press('Space')
  await expect(summary).toBeFocused()
  await summary.fill('My own words about the house rules.')
  await panel.getByLabel('Definition').first().fill('Gloves, glasses and boots.')
  await panel.getByRole('button', { name: 'Keep edits' }).focus()
  await page.keyboard.press('Enter')
  await expect(panel.locator('[data-draft-label]')).toHaveText('Edited and reviewed')
  const [kept] = await called(page, 'studio_keep_draft')
  const text = JSON.parse(String(kept?.args.text)) as { summary: string, key_terms: { definition: string }[] }
  expect(text.summary).toBe('My own words about the house rules.')
  expect(text.key_terms[0]?.definition).toBe('Gloves, glasses and boots.')
})

test('Discard by keyboard removes the draft and stores nothing', async ({ page }) => {
  await open(page)
  const panel = await ask(page)
  await panel.getByRole('button', { name: 'Discard' }).focus()
  await page.keyboard.press('Enter')
  await expect(page.locator('[data-draft-panel]')).toHaveCount(0)
  expect(await called(page, 'studio_discard_draft')).toHaveLength(1)
  expect(await called(page, 'studio_keep_draft')).toHaveLength(0)
})

test('an unreviewed draft holds publishing until the author decides', async ({ page }) => {
  await open(page)
  await ask(page)
  await page.getByRole('navigation', { name: 'Course creation stages' }).getByRole('button').last().click()
  await expect(page.getByText('Keep, edit or discard the machine-made drafts in: House rules')).toBeVisible()
})

test('a malformed reply is discarded with the lesson untouched, and can be asked for again', async ({ page }) => {
  await open(page)
  await malformed(page)
  await page.locator('[data-draft-open]').click()
  await page.getByRole('button', { name: 'Ask for a draft' }).click()
  const panel = page.locator('[data-draft-panel]')
  await expect(panel).toHaveAttribute('data-status', 'failed')
  await expect(panel.getByRole('alert')).toContainText('discarded')
  await expect(panel.locator('[data-draft-label]')).toHaveCount(0)
  expect((await fixture(page)).draftReply).toBe('malformed')
  await expect(panel.getByRole('button', { name: 'Try again' })).toBeVisible()
})

import { expect, test, type Page } from '@playwright/test'
import { THEMES, horizontalOverflow, openShell, type ShellOptions } from './appShellHelpers'

// The notebook and the notes beside a lesson, used as a learner would.

const PHONE = { width: 360, height: 800 }
const DESKTOP = { width: 1280, height: 800 }
/** The address follows the note on show, so the page opens at one. */
const NOTE = '/learning/notebook?note=note-1'
const open = (page: Page, options: ShellOptions & { notes?: string } = {}, path = NOTE) =>
  openShell(page, path, { viewport: DESKTOP, ...options, extra: options.notes ? `&notes=${options.notes}` : '' })
const editor = (page: Page) => page.getByTestId('note-editor')
const rows = (page: Page) => page.getByTestId('note-row')

for (const theme of THEMES) for (const [size, viewport] of [['phone', PHONE], ['desktop', DESKTOP]] as const) {
  test(`every notebook screen fits (${size}, ${theme})`, async ({ page }) => {
    const fits = async () => expect(await horizontalOverflow(page)).toEqual({ scrollers: [], outside: [] })
    await open(page, { theme, viewport }, NOTE)
    await expect(editor(page).getByRole('heading', { name: 'Why merge sort is stable' })).toBeVisible()
    await expect(editor(page).locator('math').first()).toBeVisible()
    await fits()
    await editor(page).getByTestId('note-write').click()
    await expect(editor(page).getByRole('toolbar')).toBeVisible()
    await fits()
    await editor(page).getByTestId('note-ask').click()
    await expect(page.getByRole('dialog').getByTestId('make-question')).toBeVisible()
    await fits()
    await open(page, { theme, viewport, notes: 'paused' }, NOTE)
    await expect(page.getByTestId('notes-paused')).toBeVisible()
    await open(page, { theme, viewport }, '/learning/notebook?view=plan')
    await expect(page.getByTestId('study-plan-view')).toBeVisible()
    await fits()
  })
}

test('both panes stay inside the window under the translation notice', async ({ page }) => {
  await open(page, { locale: 'hi' })
  await expect(editor(page)).toBeVisible()
  await expect.poll(() => page.getByRole('main').evaluate(el => el.scrollHeight - el.clientHeight)).toBeLessThanOrEqual(1)
})

test('a note shows no picture from elsewhere', async ({ page }) => {
  const remote: string[] = []
  page.on('request', request => { if (request.url().includes('example.org')) remote.push(request.url()) })
  await open(page, {}, NOTE)
  await expect(editor(page).getByTestId('note-paper')).toContainText('A diagram')
  await expect(editor(page).locator('img')).toHaveCount(0)
  expect(remote).toEqual([])
})

test('typing saves itself and survives moving to another note', async ({ page }) => {
  await open(page, {}, NOTE)
  await editor(page).getByTestId('note-write').click()
  await editor(page).getByTestId('note-source').fill('Ties keep their order.')
  await rows(page).filter({ hasText: 'Find a smaller example' }).click()
  await expect(editor(page).getByTestId('note-paper')).toContainText('Try just three cards.')
  await rows(page).filter({ hasText: 'Why merge sort is stable' }).click()
  await expect(editor(page).getByTestId('note-paper')).toHaveText('Ties keep their order.')
})

test('the format buttons mark the selected text', async ({ page }) => {
  await open(page, {}, NOTE)
  await editor(page).getByTestId('note-write').click()
  const source = editor(page).getByTestId('note-source')
  await source.fill('stable sort')
  await source.evaluate((el: HTMLTextAreaElement) => el.setSelectionRange(0, 6))
  await editor(page).getByRole('button', { name: 'Bold' }).click()
  await expect(source).toHaveValue('**stable** sort')
  await editor(page).getByTestId('note-preview').click()
  await expect(editor(page).getByTestId('note-paper').locator('strong')).toHaveText('stable')
})

test('a thought goes to the Inbox, then into a course', async ({ page }) => {
  await open(page, { notes: 'empty' }, '/learning/notebook')
  await page.getByRole('button', { name: 'Write a note' }).click()
  const dialog = page.getByRole('dialog')
  await dialog.getByRole('textbox').fill('Ask why quicksort is not stable')
  await dialog.getByRole('textbox').press('ControlOrMeta+Enter')
  await expect(dialog).toHaveCount(0)
  await expect(rows(page)).toHaveCount(1)
  await expect(rows(page)).toContainText('Inbox')
  await editor(page).getByTestId('note-file').click()
  await dialog.getByTestId('file-target').selectOption({ label: 'Graph theory' })
  await dialog.getByRole('button', { name: 'Move note' }).click()
  await expect(page.getByRole('status').filter({ hasText: 'Moved to Graph theory' })).toBeVisible()
  await expect(rows(page)).toContainText('Graph theory')
})

test('a draft waits when its dialog closes', async ({ page }) => {
  await open(page)
  await page.getByTestId('new-note').click()
  await page.getByRole('dialog').getByRole('textbox').fill('Half a thought')
  await page.getByRole('dialog').getByRole('button', { name: 'Close' }).click()
  await page.getByTestId('new-note').click()
  await expect(page.getByRole('dialog').getByRole('textbox')).toHaveValue('Half a thought')
})

test('Trash can be undone, and emptied for good', async ({ page }) => {
  await open(page, {}, NOTE)
  const trash = async () => {
    await editor(page).getByTestId('note-more').click()
    await page.getByTestId('note-trash').click()
  }
  await trash()
  await expect(rows(page)).toHaveCount(2)
  await page.getByRole('button', { name: 'Undo' }).click()
  await expect(rows(page)).toHaveCount(3)
  await trash()
  await page.getByTestId('notes-place').selectOption('trash')
  await expect(rows(page)).toHaveCount(1)
  await page.getByRole('button', { name: 'Empty Trash' }).click()
  await page.getByRole('dialog').getByRole('button', { name: 'Empty Trash' }).click()
  await expect(rows(page)).toHaveCount(0)
})

test('two versions are compared, and one chosen', async ({ page }) => {
  await open(page, { notes: 'versions' })
  await rows(page).filter({ hasText: 'Two versions' }).click()
  await editor(page).getByRole('button', { name: 'Compare' }).click()
  const versions = page.getByTestId('note-versions')
  await expect(versions).toContainText('Take the left item first')
  await expect(versions).toContainText('the earlier runner wins')
  await versions.getByRole('button', { name: 'Use this one' }).last().click()
  await expect(editor(page).getByTestId('note-paper')).toHaveText('Use <= so the earlier runner wins a tie.')
  await expect(rows(page).filter({ hasText: 'Two versions' })).toHaveCount(0)
})

test('search finds words in a long notebook and marks them', async ({ page }) => {
  await open(page, { notes: 'many' })
  await expect(rows(page)).toHaveCount(50)
  await rows(page).last().scrollIntoViewIfNeeded()
  await expect(rows(page)).toHaveCount(100)
  await page.getByTestId('notes-search').fill('three cards')
  await expect(rows(page)).toHaveCount(1)
  await expect(rows(page).locator('mark')).toHaveText('three cards')
})

test('on a phone a note takes the page, and Back returns to the same place in the list', async ({ page }) => {
  await open(page, { viewport: PHONE, notes: 'many' }, '/learning/notebook')
  const main = page.getByRole('main')
  await expect(editor(page)).toHaveCount(0)
  const row = rows(page).nth(30)
  await row.scrollIntoViewIfNeeded()
  const top = await main.evaluate(el => el.scrollTop)
  expect(top).toBeGreaterThan(500)
  await row.click()
  await expect(editor(page)).toBeVisible()
  await expect(rows(page).first()).toBeHidden()
  await expect.poll(() => main.evaluate(el => el.scrollTop)).toBe(0)
  await page.getByTestId('note-back').click()
  await expect(editor(page)).toHaveCount(0)
  await expect.poll(() => main.evaluate(el => el.scrollTop)).toBe(top)
})

test('selected words become a question, asked from memory first', async ({ page }) => {
  await open(page, {}, NOTE)
  await editor(page).getByTestId('note-write').click()
  const source = editor(page).getByTestId('note-source')
  await source.evaluate((el: HTMLTextAreaElement) => { el.focus(); el.setSelectionRange(0, 49); el.dispatchEvent(new Event('select')) })
  await editor(page).getByRole('button', { name: 'Ask about this' }).click()
  const dialog = page.getByRole('dialog')
  await expect(dialog.getByLabel('Answer')).toHaveValue('Take the left item first when the keys are equal.')
  await dialog.getByLabel('Question').fill('What keeps merge sort stable?')
  await dialog.getByRole('button', { name: 'Ask me later' }).click()
  await page.getByRole('button', { name: 'Review · 2' }).click()
  await expect(dialog.getByTestId('recall-answer')).toHaveCount(0)
  await dialog.getByRole('button', { name: 'Show answer' }).click()
  await dialog.getByRole('button', { name: 'Got it' }).click()
  await expect(dialog).toContainText('What keeps merge sort stable?')
})

for (const viewport of [DESKTOP, PHONE]) {
  test(`notes open beside the lesson at ${viewport.width}`, async ({ page }) => {
    await open(page, { viewport }, '/learn/course-sorting')
    await page.getByTestId('player-note-btn').click()
    const dock = page.getByTestId('notes-dock')
    await expect(dock).toContainText('Insertion sort keeps the left side sorted.')
    const lesson = (await page.locator('[data-lesson-body]').boundingBox())!
    const beside = (await dock.boundingBox())!
    // The lesson stays in view: nothing covers it.
    if (viewport === DESKTOP) expect(lesson.x + lesson.width).toBeLessThanOrEqual(beside.x + 1)
    else expect(lesson.y + Math.min(lesson.height, 200)).toBeLessThanOrEqual(beside.y + 1)
    expect(lesson.height).toBeGreaterThan(150)
    expect(await horizontalOverflow(page)).toEqual({ scrollers: [], outside: [] })
    await dock.getByRole('textbox').fill('Compare neighbours')
    await dock.getByRole('button', { name: 'Close notes' }).click()
    await page.getByTestId('player-note-btn').click()
    await expect(dock.getByRole('textbox')).toHaveValue('Compare neighbours')
    await dock.getByRole('button', { name: 'Save note' }).click()
    await expect(dock).toContainText('This lesson · 3')
    await expect(dock.getByRole('textbox')).toHaveValue('')
  })
}

test('text selected in the lesson can be quoted', async ({ page }) => {
  await open(page, {}, '/learn/course-sorting')
  await page.getByTestId('player-note-btn').click()
  const dock = page.getByTestId('notes-dock')
  await page.locator('[data-lesson-body] p', { hasText: 'step 1' }).first().evaluate((el) => {
    const range = document.createRange()
    range.selectNodeContents(el)
    const selection = window.getSelection()!
    selection.removeAllRanges()
    selection.addRange(range)
  })
  await dock.getByTestId('note-quote').click()
  await expect(dock.getByRole('textbox')).toHaveValue(/^> .*step 1: compare/)
  await expect(dock.getByTestId('note-quote')).toHaveCount(0)
})

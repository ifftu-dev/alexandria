import { expect, test } from '@playwright/test'

// An instructor gives a video captions by hand, one file for each language.

const captions = (text: string) => ({ name: 'lesson.vtt', mimeType: 'text/vtt', buffer: Buffer.from(`WEBVTT\n\n00:00.000 --> 00:01.000\n${text}\n`) })

for (const [width, theme] of [[1280, 'light'], [360, 'dark']] as const) {
  test(`an instructor adds, replaces and removes captions at ${width}px`, async ({ page }, info) => {
    await page.setViewportSize({ width, height: 800 })
    await page.emulateMedia({ colorScheme: theme })
    await page.goto(`/tests/desktop-ui/?screen=course-editor&filmed&theme=${theme}`)
    await page.locator('[data-outline-element]').nth(2).click()
    const section = page.getByRole('region', { name: 'Captions' })
    const language = section.getByLabel('Language of the captions')
    const file = section.getByTestId('captions-file')

    await file.setInputFiles({ name: 'notes.srt', mimeType: 'text/plain', buffer: Buffer.from('only notes') })
    await expect(section.getByRole('alert')).toHaveText('These captions were not added. No captions were found in this file. Choose a .vtt or .srt file')
    await file.setInputFiles(captions('Hello'))
    await expect(section.getByRole('alert')).toHaveCount(0)
    await expect(section.getByRole('listitem')).toHaveText(/English/)
    await expect(section.getByRole('button', { name: 'Replace captions' })).toBeVisible()

    await language.selectOption('hi')
    await expect(section.getByRole('button', { name: 'Add captions' })).toBeVisible()
    await file.setInputFiles(captions('नमस्ते'))
    await expect(section.getByRole('listitem')).toHaveCount(2)
    await section.scrollIntoViewIfNeeded()
    await page.screenshot({ path: info.outputPath('editor.png') })
    await section.getByRole('button', { name: 'Remove Hindi captions' }).click()
    await expect(section.getByRole('listitem')).toHaveCount(1)
    const outline = (await page.getByRole('button', { name: '+ Add chapter' }).boundingBox())!
    expect(outline.x + outline.width, 'the curriculum fits its card').toBeLessThanOrEqual(width - 24)
  })
}

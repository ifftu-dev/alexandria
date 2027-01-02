import { expect, test, type Page } from '@playwright/test'

// A lesson video planned, recorded and made in the real course editor.

interface Fixture { called: (command: string) => { args: Record<string, unknown> }[] }
const called = (page: Page, command: string) => page.evaluate(
  name => (window as unknown as { courseEditorFixture: Fixture }).courseEditorFixture.called(name).map(call => call.args), command)
const fits = (page: Page) => page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth)
type Plan = { voice: string | null, scenes: { narration: string, locked: boolean, picture: { layout: string, items?: { label: string, at?: number }[] }, recording?: { said: string, cuts: number[] } }[] }
const saved = async (page: Page) => (await called(page, 'studio_video_save')).slice(-1)[0]?.plan as Plan

async function open(page: Page, theme: string, query = '') {
  await page.goto(`/tests/desktop-ui/?screen=course-editor&theme=${theme}${query}`)
  await expect(page.locator('[data-outline-element]')).toHaveCount(2, { timeout: 15000 })
  await page.locator('[data-video-open]').click()
  const studio = page.locator('[data-video-studio]')
  await expect(studio.locator('[data-video-scene]')).toHaveCount(1)
  return studio
}

for (const [width, theme] of [[1280, 'light'], [1280, 'dark'], [360, 'light'], [360, 'dark']] as const) {
  test(`an instructor plans scenes at ${width}px in ${theme}`, async ({ page }, info) => {
    await page.setViewportSize({ width, height: 844 })
    const studio = await open(page, theme)
    await expect(studio.locator('[data-scene-words] textarea')).toHaveValue('Read this first.')
    await studio.getByRole('button', { name: 'Add scene' }).click()
    await expect(studio.getByRole('status').first()).toHaveText('Not saved: a field is empty')
    await studio.locator('[data-scene-words] textarea').fill('Wear your gear. Then find the exits. Last, ask who is in charge.')
    await studio.locator('[data-scene-layout]').selectOption({ label: 'Steps' })
    const steps = studio.locator('[data-activity-field="items"] [data-activity-field="label"] input')
    await steps.nth(0).fill('Gear')
    await steps.nth(1).fill('Exits')
    await studio.locator('[data-activity-field="at"] input').nth(1).fill('2')
    await expect(studio.getByRole('status').first()).toHaveText('Saved')
    const plan = await saved(page)
    expect(plan.scenes[1]!.picture).toMatchObject({ layout: 'steps', items: [{ label: 'Gear' }, { label: 'Exits', at: 2 }] })
    expect(plan.scenes[1]!.picture.items![0]).not.toHaveProperty('at')
    await studio.screenshot({ path: info.outputPath('scene.png') })
    expect(await fits(page)).toBe(true)

    await studio.getByText('Lock this scene').click()
    await expect(studio.locator('[data-scene-words] textarea')).toBeDisabled()
    await studio.getByRole('button', { name: 'Move earlier' }).click()
    await expect(studio.locator('[data-video-scene]').first()).toContainText('Locked')

    await studio.getByRole('button', { name: 'Whole video' }).click()
    await expect(studio.locator('[data-voice-download]')).toContainText('one-time download of 342 MB')
    await expect(studio.getByRole('button', { name: 'Make the video' })).toBeDisabled()
    await studio.screenshot({ path: info.outputPath('voice.png') })
    expect(await fits(page)).toBe(true)
    await studio.getByRole('button', { name: 'Download voice' }).click()
    await expect(studio.getByRole('button', { name: 'Make the video' })).toBeEnabled()
    await expect(studio.locator('[data-voice-download]')).toHaveCount(0)
  })
}

test('a made video is watched to its end before it is kept', async ({ page }, info) => {
  test.setTimeout(120_000)
  const studio = await open(page, 'light', '&voice')
  await studio.locator('[data-scene-words] textarea').fill('Read this first. Then begin.')
  await studio.getByRole('button', { name: 'Make the video' }).click()
  const review = studio.locator('[data-video-review]')
  const refusal = studio.getByText('This computer cannot write this kind of video.')
  await expect(review.or(refusal)).toBeVisible({ timeout: 90_000 })
  test.skip(await refusal.isVisible(), 'this browser ships no H.264 encoder')
  await expect(review.locator('[data-video-credit]')).toContainText('AI model Kokoro 82M')
  await expect(review.locator('[data-video-credit]')).toContainText('Fixture instructor')
  const keep = review.getByRole('button', { name: 'Keep in course draft' })
  const checked = review.getByRole('checkbox')
  await expect(checked).toBeDisabled()
  // Jumping to the end is not watching.
  await review.locator('video').evaluate((video: HTMLVideoElement) => { video.muted = true; video.currentTime = video.duration - 0.2 })
  await page.waitForTimeout(500)
  await expect(checked).toBeDisabled()
  await review.screenshot({ path: info.outputPath('review.png') })
  await review.locator('video').evaluate((video: HTMLVideoElement) => video.play())
  await expect(checked).toBeEnabled({ timeout: 30_000 })
  await checked.check()
  await keep.click()
  await expect(page.locator('[data-outline-element]')).toHaveCount(3)
  const kept = (await called(page, 'studio_video_keep'))[0]!.video as { captions: string, seconds: number, chapters: unknown[] }
  expect(kept.captions).toContain('Then begin.')
  expect(kept.chapters).toHaveLength(1)
  expect(kept.seconds).toBeGreaterThan(5)
})

test('an instructor records a scene and moves a sentence break', async ({ page, browserName }) => {
  test.skip(browserName !== 'chromium', 'only Chromium has a pretend microphone')
  await page.addInitScript(() => {
    // Two sentences: sound, a pause, sound.
    navigator.mediaDevices.getUserMedia = async () => {
      const context = new AudioContext(), tone = context.createOscillator(), level = context.createGain(), out = context.createMediaStreamDestination()
      const now = context.currentTime
      for (const [at, value] of [[0, 0.5], [0.8, 0], [1.3, 0.5]] as const) level.gain.setValueAtTime(value, now + at)
      tone.connect(level).connect(out); tone.start()
      return out.stream
    }
  })
  const studio = await open(page, 'light')
  await studio.locator('[data-scene-words] textarea').fill('Read this first. Then begin.')
  await studio.getByRole('button', { name: 'Record my voice' }).click()
  await page.waitForTimeout(2200)
  await studio.getByRole('button', { name: /Stop recording/ }).click()
  await expect(studio.getByRole('button', { name: 'Record again' })).toBeVisible()
  await expect.poll(async () => (await saved(page))?.scenes[0]!.recording?.cuts.length).toBe(3)
  const first = (await saved(page)).scenes[0]!.recording!.cuts[1]!
  expect(first).toBeGreaterThan(0.7)
  expect(first).toBeLessThan(1.5)
  await expect(studio.getByRole('button', { name: 'Make the video' })).toBeEnabled()
  await studio.getByText('Adjust sentence breaks').click()
  await studio.getByLabel('Break after sentence 1').fill('0.5')
  await expect.poll(async () => (await saved(page)).scenes[0]!.recording!.cuts[1]).toBeCloseTo(0.5, 1)
  await studio.locator('[data-scene-words] textarea').fill('Read this first. Then stop.')
  await expect(studio.getByText('The words changed after you recorded.')).toBeVisible()
})

for (const [width, theme] of [[1280, 'light'], [360, 'dark']] as const) {
  test(`AI drafts the scenes around a locked one at ${width}px in ${theme}`, async ({ page }, info) => {
    await page.setViewportSize({ width, height: 844 })
    const studio = await open(page, theme, '&voice')
    const words = studio.locator('[data-scene-words] textarea')
    await words.fill('I open every lesson myself.')
    await studio.getByText('Lock this scene').click()
    await studio.locator('[data-draft-scenes]').click()
    const form = studio.locator('[data-video-draft]')
    await expect(form.locator('[data-draft-destination]')).toContainText('Sends the lesson title and text to')
    await expect(form.getByText('Every scene is locked.')).toBeVisible()
    await expect(form.getByRole('button', { name: 'Ask for a draft' })).toBeDisabled()
    await form.getByRole('button', { name: 'Cancel' }).click()
    await studio.getByRole('button', { name: 'Add scene' }).click()
    await studio.locator('[data-draft-scenes]').click()
    await studio.screenshot({ path: info.outputPath('ask.png') })
    expect(await fits(page)).toBe(true)
    expect(await called(page, 'studio_send_draft')).toHaveLength(0)
    await form.getByRole('button', { name: 'Ask for a draft' }).click()

    const scenes = studio.locator('[data-video-scene]')
    await expect(scenes).toHaveCount(10)
    expect((await called(page, 'studio_prepare_scenes'))[0]).toMatchObject({ elementId: 'element-text', scene: null })
    await expect(words).toHaveValue('I open every lesson myself.')
    await expect(studio.locator('[data-scenes-placed]')).toContainText('Drafted by')
    await scenes.nth(2).click()
    const doubts = studio.locator('[data-scene-doubts]')
    await expect(doubts).toContainText('Not found in the lesson: 1,200 · 240.')
    await studio.screenshot({ path: info.outputPath('drafted.png') })
    expect(await fits(page)).toBe(true)

    // A number leaves the list when it is corrected, or when it is confirmed.
    await words.fill('Maya sent 240 customers an offer.')
    await expect(doubts).toContainText('Not found in the lesson: 240.')
    await expect(studio.locator('[data-scenes-placed]').getByRole('button')).toHaveCount(0)
    await expect(studio.getByText(/^Check the numbers in scenes: 3, 6, 7, 8\.$/)).toBeVisible()
    await expect(studio.getByRole('button', { name: 'Make the video' })).toBeDisabled()
    await doubts.getByRole('button', { name: 'These are right' }).click()
    await expect(doubts).toHaveCount(0)
    for (const scene of [5, 6, 7]) {
      await scenes.nth(scene).click()
      await doubts.getByRole('button', { name: 'These are right' }).click()
    }
    await expect(studio.getByRole('button', { name: 'Make the video' })).toBeEnabled()
  })
}

test('one scene is drafted again, and the draft can be undone', async ({ page }, info) => {
  const studio = await open(page, 'light')
  await studio.getByRole('button', { name: 'Add scene' }).click()
  const words = studio.locator('[data-scene-words] textarea')
  await words.fill('My own second scene.')
  await studio.locator('[data-scene-redraft]').click()
  const form = studio.locator('[data-video-draft]')
  await form.getByLabel('What the scene should show').fill('How to check the offer')
  await expect(form.locator('[data-draft-destination]')).toContainText('It also sends what you wrote above.')
  await studio.screenshot({ path: info.outputPath('again.png') })
  await form.getByRole('button', { name: 'Ask for a draft' }).click()
  await expect(words).toHaveValue('Split the customers at random. Send the offer to one group.')
  expect((await called(page, 'studio_prepare_scenes'))[0]).toMatchObject({ scene: 'How to check the offer' })
  await expect(studio.locator('[data-video-scene]')).toHaveCount(2)
  await studio.locator('[data-scenes-placed]').getByRole('button', { name: 'Undo' }).click()
  await expect(words).toHaveValue('My own second scene.')
  await expect.poll(async () => (await saved(page))?.scenes[1]!.narration).toBe('My own second scene.')
})

import { readFileSync } from 'node:fs'
import { expect, test, type Page } from '@playwright/test'
import type { CaptionCue } from '../../src/types'
import { openShell } from './appShellHelpers'

// The bundled open-licence clips in the real course player: an upright clip and
// the WebM one play, and the notes lesson after them fits a phone screen even
// though its credit holds a long unbroken address.

const CONTENT = 'demo-world/content/'
interface Clip { id: string, title: string, format: string, width: number, duration_seconds: number, source: string }
const manifest = JSON.parse(readFileSync(`${CONTENT}open-videos.json`, 'utf8')) as { videos: Clip[], sources: Record<string, { page: string }> }

/** Opens a course whose first lesson is this clip, in the real player. */
async function openClip(page: Page, clip: Clip, lessons: Record<string, unknown>[], viewport: { width: number, height: number }, cues: CaptionCue[] = []) {
  await page.route('**/bundled-clip', route => route.fulfill({
    body: readFileSync(`${CONTENT}videos/${clip.id}.${clip.format}`),
    contentType: `video/${clip.format}`,
  }))
  // Answer the player's lesson and file commands with this clip.
  await page.addInitScript(({ lessons, cues }) => {
    type Internals = { invoke: (command: string, args?: unknown) => Promise<unknown>, convertFileSrc?: (path: string) => string }
    let internals: Internals
    Object.defineProperty(window, '__TAURI_INTERNALS__', {
      configurable: false,
      get: () => internals,
      set: () => {},
    })
    const define = Object.defineProperty
    Object.defineProperty = ((target: object, key: PropertyKey, descriptor: PropertyDescriptor) => {
      if (target !== window || key !== '__TAURI_INTERNALS__') return define(target, key, descriptor)
      const fixture = descriptor.value as Internals
      internals = {
        ...fixture,
        convertFileSrc: path => path,
        invoke: async (command, args) => {
          if (command === 'list_elements') return lessons
          if (command === 'resume_lesson') return { chapter_id: 'chapter-sorting', element_id: 'clip' }
          if (command === 'content_cache_file') return '/bundled-clip'
            if (command === 'read_video_captions') return cues
          return fixture.invoke(command, args)
        },
      }
      return target
    }) as typeof Object.defineProperty
  }, { lessons, cues })
  await openShell(page, '/learn/course-sorting', { viewport })
}

for (const id of ['ov_river_portrait', 'ov_piano_hand_webm']) {
  test(`${id} plays and its notes fit a phone`, async ({ page }) => {
    const clip = manifest.videos.find(video => video.id === id)!
    const lessons = [
      { id: 'clip', title: clip.title, element_type: 'video', content_cid: id, content_inline: null, position: 0, duration_seconds: clip.duration_seconds },
      { id: 'notes', title: `Notes: ${clip.title}`, element_type: 'text', content_cid: null, content_inline: `<h2>Credit</h2><p>Source: ${manifest.sources[clip.source]!.page}</p>`, position: 1, duration_seconds: null },
    ].map(lesson => ({ ...lesson, chapter_id: 'chapter-sorting' }))
    await openClip(page, clip, lessons, { width: 360, height: 800 })

    const video = page.locator('video').first()
    await expect.poll(() => video.evaluate((el: HTMLVideoElement) => el.videoWidth)).toBe(clip.width)
    await video.evaluate(async (el: HTMLVideoElement) => { el.muted = true; await el.play() })
    await expect.poll(() => video.evaluate((el: HTMLVideoElement) => el.currentTime)).toBeGreaterThan(0.3)

    await page.getByRole('button', { name: /next/i }).last().click()
    await expect(page.getByText(/^Source: https/)).toBeVisible()
    const body = page.locator('[data-lesson-body]').first()
    expect(await body.evaluate(el => el.scrollWidth - el.clientWidth)).toBe(0)
  })
}

const spoken: CaptionCue[] = [
  { start_ms: 0, end_ms: 1500, text: 'A river moves sand without stopping.' },
  { start_ms: 1500, end_ms: 3000, text: 'वही पानी रेत को आगे ले जाता है।' },
  ...Array.from({ length: 30 }, (_, n) => ({ start_ms: 3000 + n * 100, end_ms: 3100 + n * 100, text: `Line ${n + 3} of the transcript.` })),
]

for (const [name, viewport] of [['phone', { width: 360, height: 800 }], ['desktop', { width: 1280, height: 800 }]] as const) {
  test(`captions and the transcript follow the video on a ${name}`, async ({ page }, info) => {
    const clip = manifest.videos.find(video => video.id === 'ov_river_portrait')!
    const captions = [{ lang: 'en', cid: 'a'.repeat(64) }, { lang: 'hi', cid: 'b'.repeat(64) }]
    await openClip(page, clip, [{
      id: 'clip', chapter_id: 'chapter-sorting', title: clip.title, element_type: 'video', content_cid: clip.id, content_inline: null,
      position: 0, duration_seconds: clip.duration_seconds, captions,
    }], viewport, spoken)
    const video = page.locator('video').first()
    const caption = page.getByTestId('video-caption')
    const button = page.getByRole('button', { name: 'Captions', exact: true })
    const at = (seconds: number) => video.evaluate((el: HTMLVideoElement, to) => { el.pause(); el.currentTime = to }, seconds)

    await expect(button).toHaveAttribute('aria-pressed', 'false')
    await expect(caption).toHaveCount(0)
    await button.click()
    await expect(button).toHaveAttribute('aria-pressed', 'true')
    await at(0.5)
    await expect(caption).toHaveText(spoken[0]!.text)
    const box = (await caption.boundingBox())!
    const controls = (await page.getByRole('slider', { name: 'Seek timeline' }).boundingBox())!
    expect(box.y + box.height).toBeLessThanOrEqual(controls.y + 1)
    expect(box.x).toBeGreaterThanOrEqual(0)
    expect(box.x + box.width).toBeLessThanOrEqual(viewport.width)
    await page.screenshot({ path: info.outputPath('captions.png') })

    await page.getByRole('button', { name: 'Transcript', exact: true }).click()
    const transcript = page.getByTestId('video-transcript')
    await transcript.getByRole('button', { name: spoken[1]!.text }).click()
    await expect.poll(() => video.evaluate((el: HTMLVideoElement) => el.currentTime)).toBeCloseTo(1.5, 1)
    await expect(caption).toHaveText(spoken[1]!.text)
    await expect(transcript.locator('[aria-current]')).toContainText(spoken[1]!.text)
    await page.screenshot({ path: info.outputPath('transcript.png') })
    await at(5.45)
    await expect(transcript.locator('[aria-current]')).toBeInViewport()

    await page.keyboard.press('c')
    await expect(button).toHaveAttribute('aria-pressed', 'false')
    await expect(caption).toHaveCount(0)
  })
}

test('a video without captions offers no caption button', async ({ page }) => {
  const clip = manifest.videos.find(video => video.id === 'ov_river_portrait')!
  await openClip(page, clip, [{
    id: 'clip', chapter_id: 'chapter-sorting', title: clip.title, element_type: 'video', content_cid: clip.id, content_inline: null, position: 0, duration_seconds: clip.duration_seconds,
  }], { width: 360, height: 800 })
  await expect(page.getByRole('button', { name: 'Fullscreen' })).toBeVisible()
  await expect(page.getByRole('button', { name: /Captions|Transcript/ })).toHaveCount(0)
})

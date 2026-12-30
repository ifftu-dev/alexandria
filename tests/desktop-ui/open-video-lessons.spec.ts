import { readFileSync } from 'node:fs'
import { expect, test } from '@playwright/test'
import { openShell } from './appShellHelpers'

// The bundled open-licence clips in the real course player: an upright clip and
// the WebM one play, and the notes lesson after them fits a phone screen even
// though its credit holds a long unbroken address.

const CONTENT = 'demo-world/content/'
interface Clip { id: string, title: string, format: string, width: number, duration_seconds: number, source: string }
const manifest = JSON.parse(readFileSync(`${CONTENT}open-videos.json`, 'utf8')) as { videos: Clip[], sources: Record<string, { page: string }> }

for (const id of ['ov_river_portrait', 'ov_piano_hand_webm']) {
  test(`${id} plays and its notes fit a phone`, async ({ page }) => {
    const clip = manifest.videos.find(video => video.id === id)!
    const lessons = [
      { id: 'clip', title: clip.title, element_type: 'video', content_cid: id, content_inline: null, position: 0, duration_seconds: clip.duration_seconds },
      { id: 'notes', title: `Notes: ${clip.title}`, element_type: 'text', content_cid: null, content_inline: `<h2>Credit</h2><p>Source: ${manifest.sources[clip.source]!.page}</p>`, position: 1, duration_seconds: null },
    ].map(lesson => ({ ...lesson, chapter_id: 'chapter-sorting' }))
    await page.route('**/bundled-clip', route => route.fulfill({
      body: readFileSync(`${CONTENT}videos/${id}.${clip.format}`),
      contentType: `video/${clip.format}`,
    }))
    // Answer the player's lesson and file commands with this clip.
    await page.addInitScript(lessons => {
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
            return fixture.invoke(command, args)
          },
        }
        return target
      }) as typeof Object.defineProperty
    }, lessons)
    await openShell(page, '/learn/course-sorting', { viewport: { width: 360, height: 800 } })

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

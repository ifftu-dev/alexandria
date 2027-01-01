import { readFileSync } from 'node:fs'
import { expect, test } from '@playwright/test'
import { openShell, THEMES } from './appShellHelpers'

// A video lesson whose clip is not on the device yet: downloading, no source,
// short of space, then playing after a retry.

const CLIP = 'demo-world/content/videos/counting.mp4'
const sizes = { phone: { width: 360, height: 800 }, desktop: { width: 1280, height: 800 } }

for (const [device, viewport] of Object.entries(sizes)) {
  for (const theme of THEMES) {
    test(`a clip downloads when its lesson opens: ${device}, ${theme}`, async ({ page }) => {
      await page.route('**/downloaded-clip', route => route.fulfill({ body: readFileSync(CLIP), contentType: 'video/mp4' }))
      await page.addInitScript(() => {
        type Invoke = (command: string, args?: { event?: string, handler?: unknown }) => Promise<unknown>
        type Internals = { invoke: Invoke, convertFileSrc?: (path: string) => string, transformCallback?: (callback: (message: unknown) => void) => unknown }
        const outcomes = ['plugin-download:unavailable: file counting is unavailable', 'plugin-download:need-space:3100000 not enough space', null]
        let internals: Internals
        // The handler `listen` registers comes back as itself, to call directly.
        let heard: ((message: unknown) => void) | undefined
        const scope = window as unknown as { settleDownload: () => void }
        const define = Object.defineProperty
        define(window, '__TAURI_INTERNALS__', { configurable: false, get: () => internals, set: () => {} })
        Object.defineProperty = ((target: object, key: PropertyKey, descriptor: PropertyDescriptor) => {
          if (target !== window || key !== '__TAURI_INTERNALS__') return define(target, key, descriptor)
          const fixture = descriptor.value as Internals
          internals = {
            ...fixture,
            convertFileSrc: path => path,
            transformCallback: callback => callback,
            invoke: async (command, args) => {
              if (command === 'list_elements') {
                return [{ id: 'clip', chapter_id: 'chapter-sorting', title: 'Counting', element_type: 'video', content_cid: 'clip-hash', content_inline: null, position: 0, duration_seconds: 30 }]
              }
              if (command === 'resume_lesson') return { chapter_id: 'chapter-sorting', element_id: 'clip' }
              if (command === 'plugin:event|listen') {
                if (args?.event === 'video-download-progress') heard = args.handler as typeof heard
                return 1
              }
              if (command === 'content_cache_file') {
                heard?.({ event: 'video-download-progress', id: 1, payload: { hash: 'clip-hash', done: 1_400_000, total: 3_500_000 } })
                await new Promise<void>((resolve) => { scope.settleDownload = resolve })
                const failure = outcomes.shift()
                if (failure) throw failure
                return '/downloaded-clip'
              }
              return fixture.invoke(command, args)
            },
          }
          return target
        }) as typeof Object.defineProperty
      })
      await openShell(page, '/learn/course-sorting', { viewport, theme })

      const state = page.locator('[data-video-download]')
      const settle = () => page.evaluate(() => (window as unknown as { settleDownload: () => void }).settleDownload())
      const fits = async () => expect(await state.evaluate(el => el.scrollWidth - el.clientWidth)).toBe(0)

      await expect(state).toContainText('Getting this video ready')
      await expect(state).toContainText(/1\.4\sMB of 3\.5\sMB/)
      await fits()
      await settle()
      await expect(state).toContainText('This video needs a connection')
      await fits()
      await state.getByRole('button', { name: 'Try again' }).click()
      await expect(state).toContainText('Getting this video ready')
      await settle()
      await expect(state).toContainText(/Free up 3\.1\sMB more/)
      await fits()
      await state.getByRole('button', { name: 'Try again' }).click()
      await expect(state).toContainText('Getting this video ready')
      await settle()
      await expect(state).toHaveCount(0)
      const video = page.locator('video').first()
      await expect.poll(() => video.evaluate((el: HTMLVideoElement) => el.videoWidth)).toBeGreaterThan(0)
    })
  }
}

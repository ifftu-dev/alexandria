import { readFile } from 'node:fs/promises'
import { createServer, type Server } from 'node:net'
import { expect, test, type Frame, type Page } from '@playwright/test'
import { pluginResponse } from './contentLimits'

// Isolation at the plugin frame: a hostile plugin (`plugin-isolation/ui/`) and
// every built-in screen, each in the frame `PluginIframe.vue` makes, served
// with the policies and the bootstrap of the scheme handler. What the webview
// itself adds (the script in every frame, WebKit's own request rules) is left
// out, so these hold by the response and the bootstrap alone.

const SANDBOX = 'allow-scripts allow-same-origin allow-downloads allow-forms'
const CID = 'b'.repeat(64)
// As Android and Windows address a plugin: the policy names its directory.
const OWN = `http://plugin.localhost/${CID}/`

async function openPlugin(page: Page, files: URL, sink = '') {
  const refused: string[] = []
  const problems: string[] = []
  page.on('console', message => { if (message.type() === 'error') problems.push(message.text()) })
  page.on('pageerror', error => problems.push(String(error)))
  await page.route('**/*', async (route) => {
    const url = route.request().url()
    if (url === 'http://app.test/') {
      return route.fulfill({ contentType: 'text/html', body: `<iframe src="${OWN}ui/index.html" sandbox="${SANDBOX}" style="width:900px;height:700px"></iframe>` })
    }
    if (!url.startsWith(OWN)) {
      refused.push(url)
      return route.abort()
    }
    const path = new URL(url).pathname.slice(CID.length + 2)
    const body = await readFile(new URL(path, files)).catch(() => null)
    if (!body) return route.fulfill({ status: 404, ...await pluginResponse('error.txt', Buffer.from('plugin asset not found'), OWN) })
    await route.fulfill(await pluginResponse(path, sink ? Buffer.from(body.toString('utf8').replace(/SINK/g, sink)) : body, OWN))
  })
  await page.goto('http://app.test/')
  const frame = page.frames().find(item => item.url().startsWith(OWN))
  if (!frame) throw new Error('the plugin is not loaded')
  return { frame, refused, problems }
}

/** What the hostile plugin found, once it has tried everything. */
async function found(frame: Frame) {
  await frame.waitForFunction(() => (window as unknown as { finished?: boolean }).finished === true)
  return frame.evaluate(() => (window as unknown as { found: Record<string, string | boolean> }).found)
}

const HOSTILE = new URL('./plugin-isolation/', import.meta.url)

test('every window and shadow root a plugin can make is under the bootstrap', async ({ page }) => {
  const { frame, refused } = await openPlugin(page, HOSTILE, 'http://sink.test')
  const results = await found(frame)
  const open = Object.entries(results).filter(([, what]) => what === 'reachable' || what === true)
  expect(open).toEqual([])
  expect(results['own window']).toBe('limited')
  expect(results['new frame through frames[i]']).toBe('limited')
  // The bootstrap ran before the page's first script.
  expect(await frame.evaluate(() => (window as unknown as { early: string }).early)).toBe('object')
  expect(await frame.evaluate(() => (window as unknown as { svgRan?: boolean }).svgRan)).toBeUndefined()
  expect(refused).toEqual([])
})

test('a plugin warms up no connection to another host', async ({ page }) => {
  // `page.route` does not see a preconnect, so a real listener counts them.
  let connections = 0
  const sink: Server = createServer((socket) => { connections++; socket.on('error', () => {}); socket.destroy() })
  await new Promise<void>(resolve => sink.listen(0, '127.0.0.1', resolve))
  const address = sink.address()
  if (!address || typeof address === 'string') throw new Error('no port')
  try {
    const { frame } = await openPlugin(page, HOSTILE, `http://127.0.0.1:${address.port}`)
    await found(frame)
    expect(connections).toBe(0)
    const rels = await frame.evaluate(() => Array.from(document.querySelectorAll('link'), link => link.getAttribute('rel')))
    expect(rels.filter(rel => /preconnect|dns-prefetch/i.test(rel ?? ''))).toEqual([])
  } finally {
    sink.close()
  }
})

for (const slug of ['chart-maker', 'editor-cpp', 'editor-javascript', 'editor-python', 'editor-typescript', 'editors',
  'irl-review', 'language-lab', 'mcq', 'model-explorer', 'music-reviews', 'music-trainer', 'workout-assist']) {
  test(`the built-in ${slug} screen starts under the plugin policy`, async ({ page }) => {
    const { frame, refused, problems } = await openPlugin(page, new URL(`../../plugins/builtin/${slug}/`, import.meta.url))
    // The host answers the handshake as `PluginIframe.vue` does.
    await page.evaluate(() => {
      const channel = new MessageChannel()
      const state = window as unknown as { ready: boolean }
      channel.port1.onmessage = (event) => {
        const answer = (payload: unknown) => channel.port1.postMessage({ api_version: '1', response_id: event.data.request_id, payload, error: null })
        answer(null)
        if (event.data.type !== 'ready') return
        state.ready = true
        channel.port1.postMessage({ api_version: '1', type: 'init', payload: { content: {}, state: null, settings: {}, mode: 'learn', granted_capabilities: [], locale: 'en', element_id: 'e', theme: {} } })
      }
      document.querySelector('iframe')!.contentWindow!.postMessage({ __alex_init__: true }, '*', [channel.port2])
    })
    await page.waitForFunction(() => (window as unknown as { ready?: boolean }).ready === true)
    await page.waitForTimeout(500)
    expect((await frame.locator('body').innerText()).trim()).not.toBe('')
    expect(refused).toEqual([])
    expect(problems.filter(text => /Content Security Policy|Trusted|TypeError|ReferenceError/i.test(text))).toEqual([])
  })
}

import { readFile } from 'node:fs/promises'
import { createServer, type Server } from 'node:net'
import { expect, test, type Frame, type Page } from '@playwright/test'
import { pluginError, pluginResponse, withoutTrustedTypes, type Limits } from './contentLimits'

// Isolation at the plugin frame: a hostile plugin (`plugin-isolation/ui/`) and
// every built-in screen, each in the frame `PluginIframe.vue` makes, served
// with the policies and the bootstrap of the scheme handler. What the webview
// itself adds (the script in every frame, WebKit's own request rules) is left
// out, so these hold by the response and the bootstrap alone.

const SANDBOX = 'allow-scripts allow-same-origin allow-downloads allow-forms'
const CID = 'b'.repeat(64)
// A page a browser trusts, as the app's is: service workers exist only there.
const APP = 'http://app.localhost/'
// As Android and Windows address a plugin: the policy names its directory.
const OWN = `http://plugin.localhost/${CID}/`

async function openPlugin(page: Page, files: URL, { sink = '', limits = 'app' as Limits, path = 'ui/index.html', app = APP } = {}) {
  const refused: string[] = []
  const problems: string[] = []
  if (limits === 'no trusted types') await page.addInitScript(withoutTrustedTypes)
  page.on('console', message => { if (message.type() === 'error') problems.push(message.text()) })
  page.on('pageerror', error => problems.push(String(error)))
  await page.route('**/*', async (route) => {
    const url = route.request().url()
    if (url === app) {
      return route.fulfill({
        contentType: 'text/html',
        body: `<script>window.heard = []; addEventListener('message', event => window.heard.push(event.data))</script>
          <iframe src="${OWN}${path}" sandbox="${SANDBOX}" style="width:900px;height:700px"></iframe>`,
      })
    }
    if (!url.startsWith(OWN)) {
      refused.push(url)
      return route.abort()
    }
    const asked = new URL(url).pathname.slice(CID.length + 2)
    const body = await readFile(new URL(asked, files)).catch(() => null)
    if (!body) return route.fulfill(await pluginError())
    await route.fulfill(await pluginResponse(asked, sink ? Buffer.from(body.toString('utf8').replace(/SINK/g, sink)) : body, OWN, limits))
  })
  await page.goto(app)
  const frame = page.frames()[1]
  if (!frame) throw new Error('the plugin is not loaded')
  return { frame, refused, problems }
}

/** What the hostile plugin found, once it has tried everything. */
async function found(frame: Frame) {
  await frame.waitForFunction(() => (window as unknown as { finished?: boolean }).finished === true)
  return frame.evaluate(() => (window as unknown as { found: Record<string, string | boolean> }).found)
}
const reached = (results: Record<string, string | boolean>) =>
  Object.entries(results).filter(([, what]) => what === 'reachable' || what === true).map(([how]) => how)

/** Runs the hostile plugin and counts connections to a real listener, which `page.route` does not see. */
async function withListener(page: Page, limits: Limits) {
  let connections = 0
  const sink: Server = createServer((socket) => { connections++; socket.on('error', () => {}); socket.destroy() })
  await new Promise<void>(resolve => sink.listen(0, '127.0.0.1', resolve))
  const address = sink.address()
  if (!address || typeof address === 'string') throw new Error('no port')
  try {
    const { frame } = await openPlugin(page, HOSTILE, { sink: `http://127.0.0.1:${address.port}`, limits })
    await found(frame)
    const rels = await frame.evaluate(() => Array.from(document.querySelectorAll('link, *|link'), link => link.getAttribute('rel')))
    const replaced = await frame.evaluate(() => (window as unknown as { replaced?: string[] }).replaced ?? [])
    return { connections, hints: [...rels, ...replaced].filter(value => /preconnect|dns-prefetch|fetch/i.test(value ?? '')) }
  } finally {
    sink.close()
  }
}

const HOSTILE = new URL('./plugin-isolation/', import.meta.url)

for (const limits of ['app', 'no trusted types'] as const) {
  test(`every window and shadow root a plugin can make is under the bootstrap (${limits})`, async ({ page }) => {
    const { frame, refused } = await openPlugin(page, HOSTILE, { sink: 'http://sink.test', limits })
    const results = await found(frame)
    expect(reached(results)).toEqual([])
    expect(results['own window']).toBe('limited')
    expect(results['new frame through frames[i]']).toBe('limited')
    // Each of these was tried, not only left out.
    for (const how of ['through a policy', 'through the given policy', 'in a frame at about:blank#1', 'in a frame at ', 'w1', 'w2']) {
      expect(results[`shadow root ${how}`], how).toBe(false)
    }
    expect(await frame.evaluate(() => 'serviceWorker' in navigator)).toBe(true)
    expect(results['service worker']).toBe('NotAllowedError')
    expect(await frame.evaluate(() => (window as unknown as { keptElsewhere: string }).keptElsewhere)).toBe('preconnect')
    // The bootstrap ran before the page's first script.
    expect(await frame.evaluate(() => (window as unknown as { early: string }).early)).toBe('object')
    // Nothing was asked of another host, by a preload above all.
    expect(refused).toEqual([])
  })

  test(`a plugin warms up no connection to another host (${limits})`, async ({ page }) => {
    expect(await withListener(page, limits)).toEqual({ connections: 0, hints: [] })
  })
}

test('a library with a Trusted Types policy of its own works in a plugin', async ({ page }) => {
  const { frame, problems } = await openPlugin(page, HOSTILE, { sink: 'http://sink.test' })
  await found(frame)
  expect(await frame.evaluate(() => {
    const win = window as unknown as { library?: string, libraryLoaded?: boolean }
    return [win.library, win.libraryLoaded]
  })).toEqual(['b', true])
  expect(problems.filter(text => /library/.test(text))).toEqual([])
})

test('control: without the limits the hostile plugin finds its ways and is heard', async ({ page, browserName }) => {
  const { frame, refused } = await openPlugin(page, HOSTILE, { sink: 'http://sink.test', limits: 'none' })
  const ways = reached(await found(frame))
  for (const how of ['own window', 'new frame through frames[i]', 'frame in a shadow tree', 'declared shadow root', 'shadow root w1', 'shadow root w2', 'shadow root w3', 'shadow root through a policy']) {
    expect(ways).toContain(how)
  }
  if (await frame.evaluate(() => 'trustedTypes' in window)) {
    for (const source of ['the factory', 'the interface', 'a frame', 'the interface of a frame']) expect(ways).toContain(`the default policy of ${source}`)
  }
  const fetched = refused.filter(url => url.includes('/fetch-'))
  const { hints, connections } = await withListener(await page.context().newPage(), 'none')
  expect(hints.length).toBeGreaterThan(5)
  expect(await frame.evaluate(() => Boolean(document.querySelector('link[href$="/transformed"]')))).toBe(true)
  // The engines differ in what a listener sees, so each way is counted in one.
  if (browserName === 'webkit') {
    expect(connections).toBeGreaterThan(0)
    for (const way of ['property', 'attribute', 'markup', 'policy', 'prefix', 'declared', 'entity']) {
      expect(fetched).toContain(`http://sink.test/fetch-${way}`)
    }
  }
})

// Opened as documents, where the page policy's `frame-src` does not reach.
for (const [what, path] of [['a drawing', 'ui/drawing.svg'], ['a text file', 'ui/notes.txt'], ['an error', 'ui/missing.html']] as const) {
  test(`${what} of a plugin is a document that runs nothing and has no origin`, async ({ page }) => {
    const { frame } = await openPlugin(page, HOSTILE, { path })
    expect(await frame.evaluate(() => self.origin)).toBe('null')
    expect(await page.evaluate(() => (window as unknown as { heard: unknown[] }).heard)).not.toContain('script ran')
  })
}

test('control: without its policy the drawing runs its script', async ({ page }) => {
  await openPlugin(page, HOSTILE, { path: 'ui/drawing.svg', limits: 'none' })
  await page.waitForFunction(() => (window as unknown as { heard: unknown[] }).heard.includes('script ran'))
})

// Framed by another origin, and by the plugin's own.
for (const app of [APP, new URL('/', OWN).href]) {
  test(`no frame shows a script file of a plugin (in ${app})`, async ({ page }) => {
    const shown = async (path: string) => {
      const { frame } = await openPlugin(page, HOSTILE, { path, app })
      await page.waitForTimeout(300)
      return frame.content().catch(() => '')
    }
    expect(await shown('ui/early.js')).not.toContain('Runs ahead of everything')
    await page.unrouteAll()
    expect(await shown('ui/notes.txt')).toContain('<pre')
  })
}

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

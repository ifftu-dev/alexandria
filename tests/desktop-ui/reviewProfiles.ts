// The editor, player and inbox call their native handlers in three independent
// profiles. Only the OS picker, app shell and webview navigation need adapters.
import { spawn, execFile } from 'node:child_process'
import { createInterface } from 'node:readline'
import { promisify } from 'node:util'
import { readFile } from 'node:fs/promises'
import type { Browser, Page } from '@playwright/test'
import { pluginBootstrap } from './contentLimits'

type Role = 'author' | 'learner' | 'ta'

export async function buildReviewHost() {
  if (process.env.REVIEW_ACCEPTANCE_HOST) return process.env.REVIEW_ACCEPTANCE_HOST
  const { stdout } = await promisify(execFile)('cargo', ['test', '-p', 'alexandria-node',
    '--test', 'instructor_submissions_e2e', '--no-run', '--message-format=json'], { maxBuffer: 64 * 1024 * 1024 })
  for (const line of stdout.split('\n').filter(Boolean)) {
    const artifact = JSON.parse(line)
    if (artifact.target?.name === 'instructor_submissions_e2e' && artifact.executable) return String(artifact.executable)
  }
  throw Error('Cargo did not build the instructor acceptance test')
}

export function startReviewHost(executable: string) {
  const child = spawn(executable, ['--exact', 'browser_profile_host', '--ignored', '--nocapture'])
  let serial = 0
  const pending = new Map<number, { resolve: (value: unknown) => void, reject: (error: Error) => void }>()
  const response = (id: number) => new Promise<unknown>((resolve, reject) => pending.set(id, { resolve, reject }))
  const ready = response(0) as Promise<{ course: string, ta: string }>
  let diagnostics = ''
  child.stderr.on('data', chunk => { diagnostics = (diagnostics + chunk).slice(-5000) })
  createInterface({ input: child.stdout }).on('line', line => {
    if (!line.startsWith('REVIEW_IPC ')) return
    const { id, result } = JSON.parse(line.slice(11))
    const receiver = pending.get(id)
    if (!receiver) return
    pending.delete(id)
    if ('Err' in result) receiver.reject(Error(String(result.Err)))
    else receiver.resolve(result.Ok)
  })
  const closed = new Promise<void>(resolve => child.on('close', code => {
    for (const receiver of pending.values()) receiver.reject(Error(`native profile host exited (${code}): ${diagnostics}`))
    pending.clear()
    resolve()
  }))
  return {
    ready,
    call(actor: Role, command: string, args: unknown = {}) {
      if (child.exitCode !== null || child.signalCode) throw Error(`native profile host exited: ${diagnostics}`)
      const id = ++serial
      const result = response(id)
      child.stdin.write(JSON.stringify({ id, actor, command, args }) + '\n')
      return result
    },
    async close() {
      child.stdin.end()
      const timeout = setTimeout(() => child.kill(), 10000)
      try { await closed } finally { clearTimeout(timeout) }
    },
  }
}

export async function reviewPage(browser: Browser, width: number, role: Role, host: ReturnType<typeof startReviewHost>) {
  const context = await browser.newContext({ viewport: { width, height: 800 }, baseURL: `http://127.0.0.1:${process.env.DESKTOP_UI_PORT ?? '5184'}` })
  context.setDefaultTimeout(20_000)
  const page = await context.newPage()
  await page.exposeBinding('reviewCommand', ({ frame }, command: string, args: unknown) => {
    if (frame !== page.mainFrame()) throw Error('Only the app window can dispatch native commands')
    return host.call(role, command, args)
  })
  await page.addInitScript(({ role, width }) => {
    sessionStorage.setItem('instructor-ui-fixture', role)
    Object.defineProperty(window, '__TAURI_OS_PLUGIN_INTERNALS__', { configurable: true, value: { platform: width < 640 ? 'android' : 'windows' } })
  }, { role, width })
  const [html, bootstrap, script] = await Promise.all([
    readFile('plugins/builtin/irl-review/ui/index.html', 'utf8'), pluginBootstrap(),
    readFile('plugins/builtin/irl-review/ui/app.js', 'utf8'),
  ])
  await page.route('**/*', route => {
    const url = new URL(route.request().url())
    if (url.hostname === 'plugin.localhost') {
      if (url.pathname.endsWith('/ui/app.js')) return route.fulfill({ contentType: 'text/javascript', body: script })
      return route.fulfill({ contentType: 'text/html', body: html.replace('<head>', () => '<head><script>' + bootstrap + '</script>') })
    }
    if (url.hostname === '127.0.0.1' && route.request().isNavigationRequest())
      return route.fulfill({ contentType: 'text/html', body: '<!doctype html><meta name="viewport" content="width=device-width,initial-scale=1"><div id="app"></div><script type="module" src="/tests/desktop-ui/main.ts"></script>' })
    return route.continue()
  })
  return page
}

export async function chooseSample(page: Page, label: string) {
  await page.evaluate(label => {
    const canvas = document.createElement('canvas')
    canvas.width = 760
    canvas.height = 520
    const ctx = canvas.getContext('2d')!
    ctx.fillStyle = 'white'
    ctx.fillRect(0, 0, canvas.width, canvas.height)
    ctx.strokeStyle = '#693810'
    ctx.lineWidth = 10
    ctx.beginPath()
    ctx.moveTo(145, 45)
    ctx.lineTo(140, 260)
    ctx.lineTo(95, 430)
    ctx.moveTo(140, 240)
    ctx.lineTo(213, 355)
    ctx.stroke()
    ctx.fillStyle = 'black'
    ctx.font = '32px sans-serif'
    ctx.fillText(label, 240, 220)
    sessionStorage.setItem('sample-png', canvas.toDataURL('image/png').split(',')[1]!)
    sessionStorage.setItem('sample-name', label.includes('cm') ? 'taproot-with-units.png' : 'taproot.png')
  }, label)
}

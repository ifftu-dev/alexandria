import { expect, test, type Browser, type Page } from '@playwright/test'

/** The longest main-thread task panning may cause. */
const LONG_TASK_BUDGET_MS = 50

interface TraceEvent { name: string; ph: string; pid: number; tid: number; ts: number; dur?: number; tdur?: number; args?: { name?: string; data?: { url?: string } } }

/**
 * Runs `gesture` under a Chromium trace and returns the page's main-thread
 * tasks: each one's CPU time (thread time) and wall time, in milliseconds.
 * The budget holds the CPU time, which the machine's other work (other specs,
 * other builds) does not stretch, so the check means the same on a loaded
 * machine as on an idle one; wall time is reported beside it.
 *
 * Only the page's own tasks count. A task that runs a script with no source
 * address is the test driver's (Playwright evaluating in the page while the
 * gesture is driven, dozens of times per gesture), and the gesture cannot
 * make it longer or shorter. Its CPU time is reported apart as `harness`,
 * so a run shows it, and left out of the budget.
 */
async function mainThreadTasks(browser: Browser, page: Page, gesture: () => Promise<void>): Promise<{ cpu: number[]; wall: number[]; harness: number[] }> {
  await browser.startTracing(page, { categories: ['devtools.timeline', 'disabled-by-default-devtools.timeline'] })
  await gesture()
  const trace = JSON.parse((await browser.stopTracing()).toString()) as { traceEvents: TraceEvent[] }
  const main = new Set(trace.traceEvents.filter(event => event.ph === 'M' && event.name === 'thread_name' && event.args?.name === 'CrRendererMain')
    .map(event => `${event.pid}:${event.tid}`))
  const onMain = trace.traceEvents.filter(event => event.ph === 'X' && main.has(`${event.pid}:${event.tid}`))
  const driverScripts = onMain.filter(event => event.name === 'EvaluateScript' && !event.args?.data?.url)
  const isDriver = (task: TraceEvent) => driverScripts.some(script => script.pid === task.pid && script.tid === task.tid
    && script.ts >= task.ts && script.ts <= task.ts + (task.dur ?? 0))
  const runTasks = onMain.filter(event => event.name === 'RunTask')
  const tasks = runTasks.filter(task => !isDriver(task))
  const cpu = (event: TraceEvent) => (event.tdur ?? event.dur ?? 0) / 1000
  return { cpu: tasks.map(cpu), wall: tasks.map(event => (event.dur ?? 0) / 1000), harness: runTasks.filter(isDriver).map(cpu) }
}

function report(label: string, tasks: { cpu: number[]; wall: number[]; harness: number[] }, testInfo: { annotations: { type: string; description?: string }[] }): number {
  const longest = Math.max(0, ...tasks.cpu), longestWall = Math.max(0, ...tasks.wall), longestHarness = Math.max(0, ...tasks.harness)
  testInfo.annotations.push(
    { type: `longest ${label} task CPU (ms)`, description: longest.toFixed(1) },
    { type: `longest ${label} task wall (ms)`, description: longestWall.toFixed(1) },
    { type: `longest test-driver task CPU during ${label} (ms, not budgeted)`, description: longestHarness.toFixed(1) },
  )
  console.log(`atlas ${label}: ${tasks.cpu.length} main-thread tasks, longest ${longest.toFixed(1)} ms CPU (${longestWall.toFixed(1)} ms wall); ${tasks.harness.length} test-driver tasks, longest ${longestHarness.toFixed(1)} ms CPU`)
  expect(tasks.cpu.length).toBeGreaterThan(0)
  return longest
}

test('a 1,500-skill atlas pans without a main-thread task over 50 ms', async ({ page, browser, browserName }, testInfo) => {
  test.skip(browserName !== 'chromium', 'Main-thread task timing comes from a Chromium trace.')
  await page.goto('/tests/desktop-ui/?screen=personal-atlas&view=detailed&scenario=scale')
  await page.getByRole('tab', { name: 'Graph', exact: true }).click()
  const atlas = page.locator('.fixture-page .atlas')
  await expect(atlas.getByRole('heading', { name: /1,?500 loaded skills/ })).toBeVisible()
  await atlas.getByRole('button', { name: 'Explore Computer Science', exact: true }).click()
  const map = atlas.locator('.atlas-map')
  await map.scrollIntoViewIfNeeded()
  await page.evaluate(() => new Promise<void>(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve()))))
  const box = await map.boundingBox()
  if (!box) throw new Error('The atlas map has no box')
  const centre = { x: box.x + box.width / 2, y: box.y + box.height / 2 }
  const startCamera = await map.getAttribute('data-camera')
  const tasks = await mainThreadTasks(browser, page, async () => {
    // Down through the field, across into its neighbours, and back up.
    for (const [dx, dy] of [[0, -240], [0, -240], [-300, 0], [-300, 0], [300, 120], [0, 240]]) {
      await page.mouse.move(centre.x, centre.y)
      await page.mouse.down()
      await page.mouse.move(centre.x + dx!, centre.y + dy!, { steps: 24 })
      await page.mouse.up()
    }
    await page.evaluate(() => new Promise<void>(resolve => setTimeout(resolve, 250)))
  })
  expect(await map.getAttribute('data-camera')).not.toBe(startCamera)
  expect(report('pan', tasks, testInfo)).toBeLessThanOrEqual(LONG_TASK_BUDGET_MS)
})

test('a 1,500-skill Simple view pans and zooms without a main-thread task over 50 ms', async ({ page, browser, browserName }, testInfo) => {
  test.skip(browserName !== 'chromium', 'Main-thread task timing comes from a Chromium trace.')
  await page.goto('/tests/desktop-ui/?screen=personal-atlas&view=simple&scenario=scale')
  await page.getByRole('tab', { name: 'Graph', exact: true }).click()
  const atlas = page.locator('.fixture-page .atlas')
  await expect(atlas.getByRole('heading', { name: /1,?500 loaded skills/ })).toBeVisible()
  const map = atlas.locator('.atlas-map.is-web')
  await expect(map.locator('.web-dot')).toHaveCount(1500)
  await map.scrollIntoViewIfNeeded()
  await page.evaluate(() => new Promise<void>(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve()))))
  const box = await map.boundingBox()
  if (!box) throw new Error('The Simple map has no box')
  // A fitted camera leaves a margin, so a corner is background: dragging it pans.
  const corner = { x: box.x + 8, y: box.y + 8 }
  const startCamera = await map.getAttribute('data-camera')
  const centre = { x: box.x + box.width / 2, y: box.y + box.height / 2 }
  const tasks = await mainThreadTasks(browser, page, async () => {
    for (const [dx, dy] of [[200, 120], [240, 60], [120, 200]]) {
      await page.mouse.move(corner.x, corner.y)
      await page.mouse.down()
      await page.mouse.move(corner.x + dx!, corner.y + dy!, { steps: 24 })
      await page.mouse.up()
    }
    // The wheel zooms about the pointer: in over the middle of the graph, and back out.
    await page.mouse.move(centre.x, centre.y)
    for (const delta of [-120, -120, -120, 120, 120, 120]) {
      await page.mouse.wheel(0, delta)
      await page.evaluate(() => new Promise<void>(resolve => requestAnimationFrame(() => resolve())))
    }
    // Long enough for the dots' buttons to finish moving after the zoom, and for the names to be placed for the camera at rest.
    await page.evaluate(() => new Promise<void>(resolve => setTimeout(resolve, 600)))
  })
  expect(await map.getAttribute('data-camera')).not.toBe(startCamera)
  expect(report('Simple pan', tasks, testInfo)).toBeLessThanOrEqual(LONG_TASK_BUDGET_MS)
})

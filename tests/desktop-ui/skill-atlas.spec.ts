import { expect, test, type Page } from '@playwright/test'

for (const theme of ['light', 'dark']) {
  test(`${theme} atlas presents the whole taxonomy and restores explicit exploration`, async ({ page }, testInfo) => {
    await page.goto(`/tests/desktop-ui/?screen=skill-atlas&view=detailed&theme=${theme}`)
    await expect(page.getByRole('heading', { name: '38 earned · 75 Ready · 113 loaded skills' })).toBeVisible()
    const rows = page.getByRole('list', { name: 'Full-label skill list' }).getByRole('button')
    await expect(page.locator('.atlas-list summary')).toContainText('113 matching skills')
    await expect(rows).toHaveCount(50)
    await page.getByRole('button', { name: 'Show 50 more skills', exact: true }).click()
    await expect(rows.nth(50)).toBeFocused()
    await page.getByRole('button', { name: 'Show 13 more skills', exact: true }).click()
    await expect(rows).toHaveCount(113)
    await page.screenshot({ path: testInfo.outputPath('overview.png'), fullPage: true })
    await page.getByRole('button', { name: 'Explore Computer Science', exact: true }).click()
    await page.getByRole('combobox', { name: 'Search all skills' }).fill('Big-O')
    const result = page.getByRole('list', { name: 'Full-label skill list' }).getByRole('button').first()
    await result.focus()
    await page.keyboard.press('Enter')
    const inspector = page.getByRole('complementary', { name: 'Skill inspector' })
    await expect(inspector.getByRole('heading', { name: 'Big-O Analysis' })).toBeVisible()
    await expect(page.locator('output')).toHaveText('')
    await page.locator('.atlas-map').press('+')
    await page.getByRole('button', { name: 'Focus dependents', exact: true }).click()
    await inspector.getByRole('button', { name: 'Collapse inspector', exact: true }).click()
    await expect(page.getByRole('status').filter({ hasText: 'Showing dependents of Big-O Analysis · 1 step' })).toBeVisible()
    await page.screenshot({ path: testInfo.outputPath('selected.png'), fullPage: true })
    await inspector.getByRole('button', { name: 'Expand inspector', exact: true }).click()
    await page.getByRole('button', { name: 'Remount explorer', exact: true }).click()
    await expect(page.getByRole('combobox', { name: 'Search all skills' })).toHaveValue('Big-O')
    await expect(page.getByRole('button', { name: 'Focus dependents', exact: true })).toHaveAttribute('aria-pressed', 'true')
    await inspector.getByRole('button', { name: 'Open skill', exact: true }).click()
    await expect(page.locator('output')).toHaveText('open-skill: skill_big_o')
    await inspector.getByRole('button', { name: 'Find learning opportunities', exact: true }).click()
    await expect(page.locator('output')).toHaveText('learn-skill: skill_big_o')
    expect(await page.evaluate(() => document.documentElement.scrollWidth > innerWidth)).toBe(false)
  })
}

test('narrow atlas supports a collapsible inspector, full long labels and reduced motion', async ({ page }, testInfo) => {
  await page.setViewportSize({ width: 390, height: 844 })
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await page.goto('/tests/desktop-ui/?screen=skill-atlas&view=detailed&theme=dark&scenario=stress')
  await page.getByRole('combobox', { name: 'Search all skills' }).fill('stewardship')
  await page.getByRole('list', { name: 'Full-label skill list' }).getByRole('button').click()
  const inspector = page.getByRole('complementary', { name: 'Skill inspector' })
  await expect(inspector.getByRole('heading', { name: /A very long skill label/ })).toBeVisible()
  await expect(inspector.getByText('Earned level unavailable', { exact: true })).toBeVisible()
  await expect(inspector.getByText('An unloaded prerequisite · Not loaded', { exact: true })).toBeVisible()
  await page.screenshot({ path: testInfo.outputPath('mobile-expanded.png'), fullPage: true })
  await inspector.getByRole('button', { name: 'Collapse inspector', exact: true }).click()
  await expect(inspector.getByRole('button', { name: 'Expand inspector', exact: true })).toHaveAttribute('aria-expanded', 'false')
  await page.screenshot({ path: testInfo.outputPath('mobile-collapsed.png'), fullPage: true })
  expect(await page.evaluate(() => document.documentElement.scrollWidth > innerWidth)).toBe(false)
})

test('Urdu RTL retains full earned meaning on narrow screens', async ({ page }, testInfo) => {
  await page.setViewportSize({ width: 390, height: 844 })
  await page.goto('/tests/desktop-ui/?screen=skill-atlas&view=detailed&theme=light&scenario=stress&locale=ur')
  // The field is named in the page's language, so it is found by its place.
  await page.locator('.atlas input[type="search"]').fill('stewardship')
  const result = page.getByRole('list').getByRole('button').filter({ hasText: 'A very long skill label' })
  await result.click()
  await expect(page.locator('html')).toHaveAttribute('dir', 'rtl')
  const atlasBounds = await page.getByRole('region').boundingBox()
  expect(atlasBounds).not.toBeNull()
  expect((atlasBounds?.x ?? 0) + (atlasBounds?.width ?? 0)).toBeLessThanOrEqual(390)
  expect(atlasBounds?.x).toBeGreaterThanOrEqual(0)
  await expect(page.getByRole('complementary').getByRole('heading', { name: /A very long skill label/ })).toBeVisible()
  expect(await page.evaluate(() => document.documentElement.scrollWidth > innerWidth)).toBe(false)
  await page.screenshot({ path: testInfo.outputPath('mobile-rtl.png'), fullPage: true })
})

test('new evidence has no visible-duration animation with system reduced motion', async ({ page }) => {
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await page.goto('/tests/desktop-ui/?screen=skill-atlas&view=detailed&theme=dark')
  await page.getByRole('button', { name: 'Explore Computer Science', exact: true }).click()
  await page.getByRole('button', { name: 'Simulate evidence update', exact: true }).click()
  await expect(page.getByRole('status').filter({ hasText: 'New evidence highlighted' })).toBeVisible()
  // Reduced motion retains 0.01ms CSS transitions for lifecycle events. A
  // browser may expose them until its next frame; reject visible-duration
  // motion immediately instead of racing that frame or waiting out a defect.
  expect(await page.getByRole('region', { name: 'Skill atlas' }).evaluate(element =>
    element.getAnimations({ subtree: true }).filter(animation =>
      Number(animation.effect?.getComputedTiming().duration) > 0.01,
    ).length,
  )).toBe(0)
  await expect(page.getByRole('status').filter({ hasText: 'New evidence highlighted' })).toHaveCount(0)
})

test('only skills whose prerequisites are all earned are emphasised as ready next', async ({ page }, testInfo) => {
  await page.goto('/tests/desktop-ui/?screen=skill-atlas&view=detailed&theme=light')
  const list = page.getByRole('list', { name: 'Full-label skill list' })
  await page.getByRole('combobox', { name: 'Search all skills' }).fill('Algorithms')
  // Sorting needs Arrays and Big-O, both earned; Greedy needs Sorting too; Graph needs neither of its two.
  const sorting = list.getByRole('button', { name: 'Sorting Algorithms, not yet earned, ready next, learning-outcome Bloom level 3 Apply', exact: true })
  await expect(sorting).toContainText('Ready next')
  await expect(list.getByRole('button', { name: 'Greedy Algorithms, not yet earned, Ready, learning-outcome Bloom level 4 Analyze', exact: true })).toBeVisible()
  await expect(list.getByRole('button', { name: 'Graph Algorithms, not yet earned, Ready, learning-outcome Bloom level 3 Apply', exact: true })).toBeVisible()
  await page.getByRole('combobox', { name: 'Search all skills' }).fill('Python')
  // No prerequisites: Ready, never ready next.
  await expect(list.getByRole('button', { name: 'Python, not yet earned, Ready, learning-outcome Bloom level 3 Apply', exact: true })).toBeVisible()
  await page.getByRole('combobox', { name: 'Search all skills' }).fill('Sorting')
  await sorting.click()
  const map = page.getByRole('group', { name: 'Skill map' })
  const node = map.getByRole('button', { name: 'Sorting Algorithms, not yet earned, ready next, learning-outcome Bloom level 3 Apply', exact: true })
  await expect(node).toBeVisible()
  await expect(node).toContainText('Ready next')
  const greedy = map.locator('.map-node').filter({ hasText: 'Greedy Algorithms' })
  const style = (locator: typeof node) => locator.evaluate(element => {
    const computed = getComputedStyle(element)
    return { border: computed.borderInlineStartWidth, background: computed.backgroundColor }
  })
  const [next, ready] = [await style(node), await style(greedy)]
  expect(next.border).toBe('7px')
  expect(ready.border).toBe('4px')
  expect(next.background).not.toBe(ready.background)
  await expect(page.getByRole('complementary', { name: 'Skill inspector' }).locator('.inspector-status')).toHaveText('◎ Ready next')
  await page.screenshot({ path: testInfo.outputPath('ready-next.png'), fullPage: true })
})

for (const width of [1280, 390]) {
  test(`at ${width}px a selection made in Simple survives the switch to Detailed and back, and the nodes travel`, async ({ page }) => {
    const errors: string[] = []
    page.on('pageerror', error => errors.push(error.message))
    await page.setViewportSize({ width, height: 844 })
    await page.goto('/tests/desktop-ui/?screen=skill-atlas&view=simple')
    const atlas = page.getByRole('region', { name: 'Skill atlas' })
    await expect(atlas.getByRole('button', { name: 'Simple', exact: true })).toHaveAttribute('aria-pressed', 'true')
    const map = atlas.getByRole('group', { name: 'Skill map' })
    await expect(map.getByRole('button')).toHaveCount(113)
    const sorting = map.getByRole('button', { name: 'Sorting Algorithms, not yet earned, ready next, learning-outcome Bloom level 3 Apply', exact: true })
    await sorting.click()
    const inspector = page.getByRole('complementary', { name: 'Skill inspector' })
    await expect(inspector.getByRole('heading', { name: 'Sorting Algorithms' })).toBeVisible()
    await atlas.getByRole('button', { name: 'Detailed', exact: true }).click()
    await expect(atlas.getByRole('status').filter({ hasText: 'Showing the Detailed view' })).toBeAttached()
    await expect(inspector.getByRole('heading', { name: 'Sorting Algorithms' })).toBeVisible()
    // Focusing its field puts the Detailed map on screen for the trip back.
    await atlas.getByRole('button', { name: 'Explore Computer Science', exact: true }).click()
    await expect(map.locator('foreignObject[data-skill]').first()).toBeAttached()
    // Inspect the rendered switch before the next paint can advance the animation clock.
    expect(await atlas.getByRole('button', { name: 'Simple', exact: true }).evaluate(async element => {
      (element as HTMLButtonElement).click()
      await new Promise<void>(resolve => queueMicrotask(resolve))
      const mapElement = document.querySelector('.atlas-map')!
      return {
        leaving: mapElement.querySelectorAll('.atlas-canvas-leaving').length,
        edgesHidden: getComputedStyle(mapElement.querySelector('.atlas-canvas:not(.atlas-canvas-leaving) .map-edges')!).opacity === '0',
        resizing: [...mapElement.querySelectorAll('foreignObject[data-skill]')].some(node => node.getAnimations()
          .some(animation => JSON.stringify((animation.effect as KeyframeEffect).getKeyframes()).includes('scale('))),
      }
    })).toEqual({ leaving: 1, edgesHidden: true, resizing: true })
    await expect(map.locator('.atlas-canvas-leaving')).toHaveCount(0)
    await expect(atlas.getByRole('status').filter({ hasText: 'Showing the Simple view' })).toBeAttached()
    await expect(sorting).toHaveAttribute('aria-pressed', 'true')
    expect(await page.evaluate(() => document.documentElement.scrollWidth > innerWidth)).toBe(false)
    expect(errors).toEqual([])
  })
}

/** Screenshots the screen with the top of the map in view: the Simple map's height follows the viewport, so it is never stretched for a whole-page shot. */
async function shootMap(page: Page, path: string) {
  await page.getByRole('group', { name: 'Skill map' }).evaluate(element => element.scrollIntoView({ block: 'center' }))
  await page.screenshot({ animations: 'disabled', path })
}

for (const theme of ['light', 'dark']) {
  for (const width of [1280, 390]) {
    test(`${theme} Simple view at ${width}px fits the whole taxonomy, lights a neighbourhood and narrows to it`, async ({ page }, testInfo) => {
      const errors: string[] = []
      page.on('pageerror', error => errors.push(error.message))
      await page.setViewportSize({ width, height: 844 })
      await page.goto(`/tests/desktop-ui/?screen=skill-atlas&view=simple&theme=${theme}`)
      await expect(page.getByRole('toolbar', { name: 'Graph view' }).getByRole('button')).toHaveText(['Simple', 'Detailed'])
      await expect(page.getByRole('button', { name: 'Simple', exact: true })).toHaveAttribute('aria-pressed', 'true')
      const map = page.getByRole('group', { name: 'Skill map' })
      await expect(map.getByRole('button')).toHaveCount(113)
      // Every dot sits inside the map: the whole taxonomy on one screen.
      const bounds = (await map.boundingBox())!
      expect(await map.locator('.web-dot').evaluateAll((dots, box) => dots.filter(dot => {
        const rect = dot.getBoundingClientRect()
        return rect.left < box.x - 1 || rect.right > box.x + box.width + 1 || rect.top < box.y - 1 || rect.bottom > box.y + box.height + 1
      }).length, bounds)).toBe(0)
      await expect(map.locator('[tabindex="0"]')).toHaveCount(1)
      expect(await page.evaluate(() => document.documentElement.scrollWidth > innerWidth)).toBe(false)
      await shootMap(page, testInfo.outputPath(`web-${theme}-${width}.png`))
      await page.getByRole('combobox', { name: 'Search all skills' }).fill('Big-O')
      await page.getByRole('list', { name: 'Full-label skill list' }).getByRole('button').first().click()
      await expect(page.getByRole('complementary', { name: 'Skill inspector' }).getByRole('heading', { name: 'Big-O Analysis' })).toBeVisible()
      await page.getByRole('combobox', { name: 'Search all skills' }).fill('')
      await expect(map.locator('.web-name')).not.toHaveCount(0)
      await shootMap(page, testInfo.outputPath(`web-selected-${theme}-${width}.png`))
      if (width === 390) await page.getByRole('button', { name: 'Display', exact: true }).click()
      await page.getByRole('button', { name: 'Around selection', exact: true }).click()
      await page.locator('.web-tools select').selectOption('2')
      const shown = await map.getByRole('button').count()
      expect(shown).toBeGreaterThan(1)
      expect(shown).toBeLessThan(113)
      await expect(map.locator('.web-name')).toHaveCount(shown)
      await shootMap(page, testInfo.outputPath(`web-narrowed-${theme}-${width}.png`))
      await page.getByRole('button', { name: 'Whole graph', exact: true }).click()
      await expect(map.getByRole('button')).toHaveCount(113)
      expect(await page.evaluate(() => document.documentElement.scrollWidth > innerWidth)).toBe(false)
      expect(errors).toEqual([])
    })
  }
}

test('Simple keyboard roving lights a dot\'s neighbours and Enter selects it', async ({ page }) => {
  await page.goto('/tests/desktop-ui/?screen=skill-atlas&view=simple&theme=light')
  const map = page.getByRole('group', { name: 'Skill map' })
  await map.locator('[tabindex="0"]').focus()
  await page.keyboard.press('ArrowRight')
  const active = page.locator(':focus')
  await expect(active).toHaveAttribute('tabindex', '0')
  const name = (await active.getAttribute('aria-label'))!
  await expect(map.locator('.web-skin.is-faded')).not.toHaveCount(0)
  await page.keyboard.press('Enter')
  const inspector = page.getByRole('complementary', { name: 'Skill inspector' })
  await expect(inspector.getByRole('heading', { level: 2 })).toHaveText(name.split(',')[0]!)
  // With nothing selected the inspector leaves the whole width to the graph.
  await page.keyboard.press('Escape')
  await expect(inspector).toBeHidden()
})

const cameraOf = async (map: import('@playwright/test').Locator) => (await map.getAttribute('data-camera'))!.split(' ').map(Number) as [number, number, number]

test('the Simple graph is found and moved with the keyboard alone: few Tab stops, slash to search, Enter to jump and to open', async ({ page }) => {
  await page.goto('/tests/desktop-ui/?screen=skill-atlas&view=simple')
  const atlas = page.getByRole('region', { name: 'Skill atlas' })
  const map = atlas.getByRole('group', { name: 'Skill map' })
  await expect(map.getByRole('button')).toHaveCount(113)
  // Each row of tools is one stop: view, Reset, search, tools, fields, then the graph.
  await atlas.getByRole('button', { name: 'Simple', exact: true }).focus()
  const stops: string[] = []
  for (let press = 0; press < 12 && !(await map.locator(':focus').count()); press++) {
    await page.keyboard.press('Tab')
    stops.push(await page.evaluate(() => (document.activeElement?.getAttribute('aria-label') ?? document.activeElement?.textContent ?? '').trim().slice(0, 24)))
  }
  expect(stops.length, stops.join(' | ')).toBeLessThanOrEqual(5)
  // Arrows move within a row.
  await atlas.getByRole('button', { name: 'Simple', exact: true }).focus()
  await page.keyboard.press('ArrowRight')
  await expect(atlas.getByRole('button', { name: 'Detailed', exact: true })).toBeFocused()
  // Slash goes to the search from anywhere in the graph; the popup lists matches and Enter jumps.
  await map.locator('[tabindex="0"]').focus()
  await page.keyboard.press('/')
  const search = atlas.getByRole('combobox', { name: 'Search all skills' })
  await expect(search).toBeFocused()
  await page.keyboard.type('sort')
  await expect(atlas.getByRole('option')).toHaveText([/Sorting Algorithms/])
  await page.keyboard.press('Enter')
  const inspector = page.getByRole('complementary', { name: 'Skill inspector' })
  await expect(inspector.getByRole('heading', { level: 2 })).toHaveText('Sorting Algorithms')
  await expect(search).toHaveValue('')
  const dot = map.getByRole('button', { name: /^Sorting Algorithms,/ })
  await expect(dot).toBeFocused()
  // The inspector is the next stop after the graph: its actions are two Tabs from the dot.
  await page.keyboard.press('Tab')
  await page.keyboard.press('Tab')
  await expect(inspector.getByRole('button', { name: 'Open skill', exact: true })).toBeFocused()
  // A relation chosen there keeps focus in the inspector, on the new skill's name.
  await inspector.locator('.inspector-relations button').first().focus()
  await page.keyboard.press('Enter')
  await expect(inspector.getByRole('heading', { level: 2 })).toBeFocused()
  await expect(inspector.getByRole('heading', { level: 2 })).not.toHaveText('Sorting Algorithms')
  // In the graph: plus zooms, Shift and an arrow pans, 0 fits, and Enter on the selected dot opens it.
  await map.locator('[aria-pressed="true"]').focus()
  const [, , fitted] = await cameraOf(map)
  await page.keyboard.press('+')
  await expect.poll(async () => (await cameraOf(map))[2]).toBeGreaterThan(fitted)
  const [x] = await cameraOf(map)
  await page.keyboard.press('Shift+ArrowRight')
  await expect.poll(async () => (await cameraOf(map))[0]).toBeGreaterThan(x)
  await page.keyboard.press('0')
  await expect.poll(async () => (await cameraOf(map))[2]).toBeCloseTo(fitted, 3)
  await expect(page.locator('output')).toHaveText('')
  await page.keyboard.press('Enter')
  await expect(page.locator('output')).toHaveText(/^open-skill: /)
})

for (const theme of ['light', 'dark']) {
  test(`${theme} Simple graph moves like a map under the mouse and uses the room it has`, async ({ page }, testInfo) => {
    await page.goto(`/tests/desktop-ui/?screen=skill-atlas&view=simple&theme=${theme}`)
    const atlas = page.getByRole('region', { name: 'Skill atlas' })
    const map = atlas.getByRole('group', { name: 'Skill map' })
    const inspector = page.getByRole('complementary', { name: 'Skill inspector' })
    await expect(map.getByRole('button')).toHaveCount(113)
    // No zoom, pan or Fit buttons: Reset is the one camera control.
    await expect(atlas.getByRole('button', { name: /^(Zoom|Move map|Fit)/ })).toHaveCount(0)
    await expect(atlas.getByRole('button', { name: 'Reset exploration', exact: true })).toBeVisible()
    // The graph takes the whole width and reaches the bottom of the window; the inspector waits for a selection.
    await expect(inspector).toBeHidden()
    const box = (await map.boundingBox())!, around = (await atlas.boundingBox())!
    expect(box.width).toBeGreaterThan(around.width - 8)
    expect(box.y + box.height).toBeGreaterThan(800 - 110)
    expect(box.y + box.height).toBeLessThanOrEqual(800)
    // At rest the graph is readable: names wherever they fit, none overlapping another.
    const names = map.locator('.web-name-box.is-quiet .web-name')
    await expect.poll(() => names.count()).toBeGreaterThan(12)
    const overlaps = await names.evaluateAll(items => {
      const boxes = items.map(item => item.getBoundingClientRect())
      return boxes.filter((a, i) => boxes.some((b, j) => j > i && a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom)).length
    })
    expect(overlaps).toBe(0)
    await page.screenshot({ animations: 'disabled', path: testInfo.outputPath(`web-rest-${theme}.png`) })
    // The wheel zooms about the pointer and the page stays put.
    const scroller = page.locator('.fixture-atlas')
    const scrollTop = await scroller.evaluate(el => el.scrollTop)
    const [, , fitted] = await cameraOf(map)
    await page.mouse.move(box.x + box.width / 2, box.y + box.height / 2)
    await page.mouse.wheel(0, -200)
    await expect.poll(async () => (await cameraOf(map))[2]).toBeGreaterThan(fitted)
    expect(await scroller.evaluate(el => el.scrollTop)).toBe(scrollTop)
    // A double click on the background zooms in again.
    const wheeled = (await cameraOf(map))[2]
    await page.mouse.dblclick(box.x + 6, box.y + 6)
    await expect.poll(async () => (await cameraOf(map))[2]).toBeGreaterThan(wheeled)
    await atlas.getByRole('button', { name: 'Reset exploration', exact: true }).click()
    await expect.poll(async () => (await cameraOf(map))[2]).toBeCloseTo(fitted, 3)
    // A click selects: the inspector floats over the graph's edge, the graph keeps its size, and the dot stays clear of it.
    const dot = map.getByRole('button', { name: /^Community Organising,/ })
    await dot.click()
    await expect(inspector.getByRole('heading', { level: 2 })).toHaveText('Community Organising')
    expect((await map.boundingBox())!.width).toBe(box.width)
    const panel = (await inspector.boundingBox())!
    expect(panel.x).toBeGreaterThan(box.x + box.width / 2)
    expect(panel.x + panel.width).toBeLessThanOrEqual(box.x + box.width)
    await expect.poll(async () => { const at = (await dot.boundingBox())!; return at.x + at.width }).toBeLessThan(panel.x)
    await page.screenshot({ animations: 'disabled', path: testInfo.outputPath(`web-selected-${theme}.png`) })
    // A double click opens the skill; a click on the background clears the selection.
    await dot.dblclick()
    await expect(page.locator('output')).toHaveText('open-skill: skill_community_organizing')
    await page.mouse.click(box.x + 6, box.y + box.height - 40)
    await expect(inspector).toBeHidden()
    expect(await page.evaluate(() => document.documentElement.scrollWidth > innerWidth)).toBe(false)
  })
}

test.describe('touch', () => {
  test.use({ hasTouch: true, isMobile: true, viewport: { width: 390, height: 844 } })
  test('on a phone a tap selects with the dot kept above the inspector sheet, a double tap does nothing more, and a tap on the background clears', async ({ page }) => {
    await page.goto('/tests/desktop-ui/?screen=skill-atlas&view=simple')
    const map = page.getByRole('group', { name: 'Skill map' })
    await expect(map.getByRole('button')).toHaveCount(113)
    await map.scrollIntoViewIfNeeded()
    const inspector = page.getByRole('complementary', { name: 'Skill inspector' })
    const dot = map.getByRole('button', { name: /^Sorting Algorithms,/ })
    const centre = async () => { const box = (await dot.boundingBox())!; return { x: box.x + box.width / 2, y: box.y + box.height / 2 } }
    let at = await centre()
    await page.touchscreen.tap(at.x, at.y)
    await expect(inspector.getByRole('heading', { level: 2 })).toHaveText('Sorting Algorithms')
    await expect(page.locator('output')).toHaveText('')
    // The sheet covers the lower part of the map: the selected dot stays in sight above it.
    await expect.poll(async () => (await centre()).y).toBeLessThan((await inspector.boundingBox())!.y)
    // A double click is for a mouse: two quick taps leave the skill selected and open nothing.
    at = await centre()
    await page.touchscreen.tap(at.x, at.y)
    await page.touchscreen.tap(at.x, at.y)
    await page.waitForTimeout(400)
    await expect(inspector.getByRole('heading', { level: 2 })).toHaveText('Sorting Algorithms')
    await expect(page.locator('output')).toHaveText('')
    // A tap on the background clears the selection and puts the sheet away.
    const box = (await map.boundingBox())!
    await page.touchscreen.tap(box.x + 8, box.y + 8)
    await expect(inspector).toBeHidden()
  })
})

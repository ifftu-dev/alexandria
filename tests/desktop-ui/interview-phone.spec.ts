import { expect, test, type Locator } from '@playwright/test'
import { callRecord, controlBar, NARROW_DESKTOP, openCall, PHONE, SMALL_PHONE, stage } from './callFixture'
import urInterviews from '../../src/locales/ur/interviews.json' with { type: 'json' }
import enInterviews from '../../src/locales/en/interviews.json' with { type: 'json' }

async function bounds(element: Locator) {
  const box = await element.boundingBox()
  expect(box).not.toBeNull()
  return box!
}

for (const platform of ['macos', 'android']) {
  test(`the interview lobby keeps the drag strip only on desktop at 900×600 (${platform})`, async ({ page }) => {
    await page.setViewportSize({ width: 900, height: 600 })
    await page.goto(`/tests/desktop-ui/?screen=call&lobby=true&platform=${platform}`)
    await expect(page.getByRole('button', { name: 'Start interview' })).toBeVisible({ timeout: 15_000 })
    const dragStrip = page.locator('[data-tauri-drag-region="deep"]')
    if (platform === 'macos') {
      await expect(page.getByRole('banner')).toHaveAttribute('data-tauri-drag-region', 'deep')
      await expect(dragStrip).toHaveCount(1)
    } else {
      await expect(page.getByRole('button', { name: 'Open search' })).toBeHidden()
      await expect(dragStrip).toHaveCount(0)
    }
  })
}

for (const seat of ['own', 'panel'] as const) {
  for (const theme of ['light', 'dark'] as const) {
    for (const viewport of [PHONE, SMALL_PHONE]) {
      test(`${seat} call uses the phone screen once at ${viewport.width} in ${theme}`, async ({ page }) => {
        const fixture = await openCall(page, { seat, theme, viewport })
        await page.addStyleTag({ content: ':root { --sat: 24px; --sab: 18px; }' })
        await expect(page.getByRole('button', { name: 'Home', exact: true })).toBeHidden()
        await expect(page.getByRole('button', { name: 'Open search' })).toBeHidden()
        expect((await bounds(page.getByRole('button', { name: 'More', exact: true }))).y).toBe(24)
        const bar = await bounds(controlBar(page))
        expect(bar.y + bar.height).toBe(viewport.height - 18)
        const buttons = controlBar(page).getByRole('button')
        await expect(buttons).toHaveCount(5)
        for (const name of ['Mute microphone', 'Turn camera off', 'Guide', 'Chat', 'End interview']) {
          const button = await bounds(controlBar(page).getByRole('button', { name, exact: true }))
          expect(button.width).toBeGreaterThanOrEqual(48)
          expect(button.height).toBeGreaterThanOrEqual(48)
          expect(button.x).toBeGreaterThanOrEqual(0)
          expect(button.x + button.width).toBeLessThanOrEqual(viewport.width)
        }
        await page.getByRole('button', { name: 'More', exact: true }).click()
        for (const name of ['Captions', 'Devices', 'Connection details', 'Sentinel live state']) {
          await expect(page.getByRole('button', { name, exact: true })).toBeVisible()
        }
        await expect(page.getByRole('button', { name: 'Share screen' })).toHaveCount(0)
        expect(fixture.offOrigin()).toEqual([])
        expect(await callRecord(page)).toMatchObject({ media: [], forbidden: [] })
      })
    }
  }
}

for (const seat of ['own', 'panel'] as const) {
  for (const theme of ['light', 'dark'] as const) {
    for (const viewport of [PHONE, SMALL_PHONE]) {
      test(`${seat} can navigate the Guide and resize its sheet at ${viewport.width} in ${theme}`, async ({ page }) => {
        await openCall(page, { seat, theme, viewport })
        const sheet = page.getByRole('region', { name: 'Call panels' })
        await expect(sheet.getByText('System design', { exact: true })).toBeVisible()
        await sheet.getByRole('button', { name: 'Next', exact: true }).click()
        await expect(sheet.getByText('Communication', { exact: true })).toBeVisible()
        await sheet.getByRole('button', { name: 'Previous', exact: true }).click()
        await expect(sheet.getByText('System design', { exact: true })).toBeVisible()
        const peek = await bounds(sheet)
        expect(peek.height).toBe(64)
        expect((await bounds(stage(page))).height).toBeGreaterThan(0)
        const handle = sheet.getByRole('button', { name: 'Resize call panel' })
        const strip = await bounds(page.locator('main header'))
        const workspaceHeight = (await bounds(controlBar(page))).y - strip.y - strip.height
        await handle.click()
        await expect(sheet.getByRole('tab', { name: 'Guide' })).toBeVisible()
        await expect.poll(async () => (await bounds(sheet)).height).toBeCloseTo(workspaceHeight / 2, 0)
        expect((await bounds(stage(page))).height).toBeGreaterThan(0)
        await handle.press('ArrowUp')
        await expect.poll(async () => (await bounds(sheet)).height).toBeCloseTo(workspaceHeight, 0)
        await handle.press('ArrowDown')
        await expect.poll(async () => (await bounds(sheet)).height).toBeCloseTo(workspaceHeight / 2, 0)
        await handle.click()
        await expect.poll(async () => (await bounds(sheet)).height).toBeCloseTo(workspaceHeight, 0)
        await handle.press('Home')
        await expect.poll(async () => (await bounds(sheet)).height).toBe(peek.height)
      })
    }
  }
}

for (const direction of ['ltr', 'rtl'] as const) {
  test(`landscape call gives the panel the last 40% in ${direction}`, async ({ page }) => {
    await openCall(page, { seat: 'panel', viewport: { width: 844, height: 390 }, locale: direction === 'rtl' ? 'ur' : 'en' })
    await expect(page.locator('html')).toHaveAttribute('dir', direction)
    await page.addStyleTag({ content: ':root { --sal: 28px; --sar: 20px; --sab: 14px; }' })
    const labels = direction === 'rtl' ? urInterviews.shell : enInterviews.shell
    const sheet = page.getByRole('region', { name: labels.panels })
    const video = await bounds(stage(page))
    const panel = await bounds(sheet)
    expect(panel.width / (video.width + panel.width)).toBeCloseTo(.4, 1)
    expect(panel.width).toBeCloseTo((844 - 28 - 20) * .4, 0)
    const bar = await bounds(controlBar(page))
    expect(bar.y + bar.height).toBe(390 - 14)
    if (direction === 'rtl') expect(panel.x + panel.width).toBeLessThanOrEqual(video.x)
    else expect(video.x + video.width).toBeLessThanOrEqual(panel.x)
    await expect(sheet.getByRole('tab', { name: labels.panel.guide })).toBeVisible()
    await sheet.getByRole('tab', { name: labels.panel.guide }).press(direction === 'rtl' ? 'ArrowLeft' : 'ArrowRight')
    await expect(sheet.getByRole('tab', { name: labels.panel.transcript })).toBeFocused()
  })
}

for (const tab of ['Chat', 'Notes']) {
  test(`the keyboard lifts the ${tab} editor and restores the half sheet after typing`, async ({ page }) => {
    await openCall(page, { viewport: SMALL_PHONE })
    const panel = page.getByRole('region', { name: 'Call panels' })
    await controlBar(page).getByRole('button', { name: tab === 'Chat' ? 'Chat' : 'Guide', exact: true }).click()
    await panel.getByRole('tab', { name: tab }).click()
    const field = panel.getByRole('textbox')
    await field.fill('Fixture draft')
    await page.evaluate(() => {
      const viewport = window.visualViewport!
      Object.defineProperty(viewport, 'height', { configurable: true, value: 430 })
      viewport.dispatchEvent(new Event('resize'))
    })
    await expect.poll(async () => (await bounds(controlBar(page))).y + (await bounds(controlBar(page))).height).toBe(430)
    const strip = await bounds(page.locator('main header'))
    await expect.poll(async () => (await bounds(panel)).y).toBeCloseTo(strip.y + strip.height, 0)
    const editor = await bounds(field)
    expect(editor.y).toBeGreaterThanOrEqual(0)
    expect(editor.y + editor.height).toBeLessThanOrEqual(430)
    await expect(field).toBeFocused()
    await page.evaluate(() => {
      Reflect.deleteProperty(window.visualViewport!, 'height')
      window.visualViewport!.dispatchEvent(new Event('resize'))
    })
    await expect.poll(async () => (await bounds(stage(page))).height).toBeGreaterThan(300)
    await expect(field).toHaveValue('Fixture draft')
  })
}

for (const seat of ['own', 'panel']) {
  for (const viewport of [PHONE, SMALL_PHONE]) {
    test(`the ${seat} lobby and call routes give the phone chrome back on exit at ${viewport.width}`, async ({ page }) => {
      await page.setViewportSize(viewport)
      await page.goto(`/tests/desktop-ui/?screen=call&lobby=true&seat=${seat}`)
      await expect(page.getByRole('button', { name: 'Start interview' })).toBeVisible()
      const home = page.getByRole('button', { name: 'Home', exact: true })
      const search = page.getByRole('button', { name: 'Open search' })
      await expect(home).toBeHidden()
      await expect(search).toBeHidden()
      const navigate = (path: string) => page.evaluate(path =>
        (window as unknown as { callFixture: { navigate(path: string): Promise<void> } }).callFixture.navigate(path), path)
      for (const [path, role, title] of [
        // The candidate's lobby states its wait as a status line, not a heading.
        ['/interview-room/fixture', 'status', 'Waiting for the panel to open the room'],
        ['/interview-call/fixture', 'heading', 'You are not in this interview'],
        ['/tutoring/fixture', 'heading', 'You are not in this session'],
      ] as const) {
        await navigate(path)
        await expect(page.getByRole(role).filter({ hasText: title })).toBeVisible()
        await expect(home).toBeHidden()
        await expect(search).toBeHidden()
      }
      await navigate('/home')
      await expect(home).toBeVisible()
      await expect(search).toBeVisible()
      expect(await callRecord(page)).toMatchObject({ media: [], forbidden: [] })
    })
  }
}

test('the Urdu Guide drawer enters from the left edge of the stage', async ({ page }) => {
  await openCall(page, { viewport: NARROW_DESKTOP, locale: 'ur' })
  await page.evaluate(() => { document.documentElement.dataset.motion = 'full' })
  await page.addStyleTag({ content: ':root { --duration-base: 60s; }' })
  await controlBar(page).getByRole('button', { name: urInterviews.shell.panel.guide, exact: true }).click()
  const panel = page.getByRole('region', { name: urInterviews.shell.panels })
  // Pause at entry and finish the motion to compare the two physical positions.
  const travel = await panel.evaluate(element => {
    const animations = element.getAnimations()
    for (const animation of animations) { animation.pause(); animation.currentTime = 0 }
    const start = element.getBoundingClientRect().x
    for (const animation of animations) animation.finish()
    return element.getBoundingClientRect().x - start
  })
  expect(travel).toBeGreaterThan(350)
})

test('the Guide and the peek keep the same criterion as coverage is marked', async ({ page }) => {
  await openCall(page, { viewport: SMALL_PHONE })
  const panel = page.getByRole('region', { name: 'Call panels' })
  await panel.getByRole('button', { name: 'Next', exact: true }).click()
  await panel.getByRole('button', { name: 'Communication', exact: true }).click()
  const criterion = panel.getByRole('button', { name: 'Testing habits Not covered' })
  await criterion.click()
  await panel.getByRole('button', { name: 'Resize call panel' }).press('Home')
  await expect(panel.getByRole('button', { name: 'Testing habits', exact: true })).toBeVisible()
})

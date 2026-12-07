import { expect, test } from '@playwright/test'
import { callRecord, controlBar, NARROW_DESKTOP, openCall, scrollingAncestors, scrollsInside, stage, transcriptList, VIEWPORTS } from './callFixture'


const SEATS = { interviewer: 'own', 'panel seat': 'panel' } as const

for (const [who, seat] of Object.entries(SEATS)) {
  for (const people of [2, 4]) {
    test(`the ${who}'s call shows ${people} people and opens no device, room or network`, async ({ page }) => {
      const { offOrigin } = await openCall(page, { seat, people })
      const tiles = stage(page).getByRole('article')
      await expect(tiles).toHaveCount(people)
      const names = await page.evaluate(() => (window as unknown as { callFixture: { people: { name: string }[] } }).callFixture.people.map(person => person.name))
      for (const name of names) await expect(tiles.getByRole('img', { name })).toBeVisible()
      const record = await callRecord(page)
      expect(record.forbidden).toEqual([])
      expect(record.media).toEqual([])
      expect(record.calls).not.toContain('tutoring_leave_room')
      expect(offOrigin()).toEqual([])
    })
  }

  for (const theme of ['light', 'dark'] as const) {
    for (const [size, viewport] of Object.entries(VIEWPORTS)) {
      test(`the ${who}'s stage and tiles have a size (${size}, ${theme})`, async ({ page }) => {
        await openCall(page, { seat, people: 4, theme, viewport })
        const box = await stage(page).boundingBox()
        // A collapsed stage still measures its 2 px tile border, so require a real stage and tile box.
        expect(box?.height ?? 0).toBeGreaterThanOrEqual(120)
        for (const tile of await stage(page).getByRole('article').all()) {
          const tileBox = await tile.boundingBox()
          expect(tileBox?.width ?? 0).toBeGreaterThanOrEqual(48)
          expect(tileBox?.height ?? 0).toBeGreaterThanOrEqual(27)
        }
      })

      test(`the ${who}'s controls stay on screen with a long transcript (${size}, ${theme})`, async ({ page }) => {
        await openCall(page, { seat, transcript: 40, theme, viewport })
        if (viewport.width < 1280) {
          await controlBar(page).getByRole('button', { name: 'Guide', exact: true }).click()
          // Let the drawer come to rest before its tabs are clicked.
          await page.getByRole('region', { name: 'Call panels' }).evaluate(element => Promise.all(element.getAnimations().map(animation => animation.finished)))
        }
        await page.getByRole('tab', { name: 'Transcript' }).click()
        await expect(transcriptList(page).getByRole('article')).toHaveCount(40)
        const bar = await controlBar(page).boundingBox()
        expect(bar).not.toBeNull()
        expect(bar!.x).toBeGreaterThanOrEqual(0)
        expect(bar!.y).toBeGreaterThanOrEqual(0)
        expect(bar!.x + bar!.width).toBeLessThanOrEqual(viewport.width + 0.5)
        expect(bar!.y + bar!.height).toBeLessThanOrEqual(viewport.height + 0.5)
        // Nothing around the controls scrolls them away; the transcript scrolls in its column.
        expect(await scrollingAncestors(page, 'call-controls')).toEqual([])
        expect(await scrollsInside(page, 'call-transcript')).toBe(true)
      })
    }
  }

  test(`the ${who}'s call fits beside the sidebar rail at 1100 pixels`, async ({ page }) => {
    await openCall(page, { seat, viewport: NARROW_DESKTOP })
    // The content area is the app's main region beside the sidebar.
    const content = await page.locator('main').first().boundingBox()
    const columns = page.getByTestId('call-column')
    await expect(columns.first()).toBeVisible()
    for (const column of await columns.all()) {
      const box = await column.boundingBox()
      expect(box).not.toBeNull()
      expect(box!.width).toBeGreaterThan(0)
      expect(box!.x).toBeGreaterThanOrEqual(content!.x - 0.5)
      expect(box!.x + box!.width).toBeLessThanOrEqual(content!.x + content!.width + 0.5)
    }
  })
}

for (const [who, seat] of Object.entries(SEATS)) {
  for (const theme of ['light', 'dark'] as const) {
    for (const viewport of [NARROW_DESKTOP, VIEWPORTS.desktop]) {
      test(`the ${who}'s call shell at ${viewport.width} in ${theme}`, async ({ page }) => {
        await openCall(page, { seat, theme, viewport })
        const bar = controlBar(page)
        await expect(bar.getByRole('button')).toHaveCount(7)
        for (const name of ['Mute microphone', 'Turn camera off', 'Share screen', 'Captions', 'Chat', 'Guide', 'End interview']) {
          await expect(bar.getByRole('button', { name, exact: true })).toBeVisible()
        }
        await expect(page.getByRole('button', { name: 'Invite', exact: true })).toHaveCount(0)
        await expect(page.getByRole('button', { name: 'End interview', exact: true })).toHaveCount(1)
        const panel = page.getByRole('region', { name: 'Call panels' })
        if (viewport.width < 1280) await expect(panel).toBeHidden()
        else await expect(panel).toBeVisible()
        await bar.getByRole('button', { name: 'Chat', exact: true }).click()
        await expect(panel.getByRole('heading', { name: 'Everyone in this call' })).toBeVisible()
        await expect(panel.getByRole('tab')).toHaveText(['Guide', 'Transcript', 'Notes', 'Chat', 'People'])
        const panelBox = (await panel.boundingBox())!
        const stageBox = (await stage(page).boundingBox())!
        expect(stageBox.x + stageBox.width).toBeLessThanOrEqual(panelBox.x + 1)
        expect(panelBox.width).toBe(400)
        await expect(page.getByText(/\d+:\d{2} \/ 45:00/)).toBeVisible()
        await page.getByRole('button', { name: 'More', exact: true }).click()
        for (const name of ['Devices', 'Connection details', 'Sentinel live state']) {
          await expect(page.getByRole('button', { name, exact: true })).toBeVisible()
        }
      })
    }
  }
}

test('the stage gives self an inset for two and equal rows for four', async ({ page }) => {
  await openCall(page)
  let tiles = stage(page).getByRole('article')
  const remote = (await tiles.first().boundingBox())!
  const self = (await tiles.last().boundingBox())!
  expect(self.width).toBeLessThan(remote.width / 2)
  expect(self.x).toBeGreaterThan(remote.x + remote.width / 2)
  expect(self.y + self.height).toBeLessThanOrEqual(remote.y + remote.height)
  await openCall(page, { people: 4 })
  tiles = stage(page).getByRole('article')
  const boxes = await Promise.all((await tiles.all()).map(tile => tile.boundingBox()))
  for (const box of boxes) expect(box!.width).toBe(boxes[0]!.width)
  expect(boxes[1]!.y).toBe(boxes[0]!.y)
  expect(boxes[3]!.y).toBeGreaterThan(boxes[0]!.y)
})

test('resizing the panel keeps the notes editor at its foot', async ({ page }) => {
  await openCall(page, { transcript: 40 })
  const panel = page.getByRole('region', { name: 'Call panels' })
  const handle = panel.getByRole('separator')
  await handle.focus()
  for (let i = 0; i < 9; i++) await handle.press('ArrowLeft')
  expect((await panel.boundingBox())!.width).toBe(480)
  for (let i = 0; i < 13; i++) await handle.press('ArrowRight')
  expect((await panel.boundingBox())!.width).toBe(360)
  await panel.getByRole('tab', { name: 'Notes' }).click()
  const editor = panel.getByRole('textbox', { name: 'Private notes' })
  await editor.fill('A long note from this interview.\n'.repeat(200))
  const box = (await panel.boundingBox())!
  const field = (await editor.boundingBox())!
  expect(box.y + box.height - field.y - field.height).toBeLessThan(85)
  expect(await scrollingAncestors(page, 'call-controls')).toEqual([])
  await controlBar(page).getByRole('button', { name: 'End interview' }).click()
  await expect(page.getByRole('dialog', { name: 'End this interview?' })).toBeVisible()
  await page.getByRole('button', { name: 'Cancel' }).click()
  await expect(stage(page)).toBeVisible()
})

for (const collapsed of [true, false]) {
  test(`the sidebar restores its saved collapsed=${collapsed} state`, async ({ page }) => {
    await openCall(page, { collapsed })
    await expect(page.getByRole('button', { name: 'Expand sidebar' })).toBeVisible()
    await controlBar(page).getByRole('button', { name: 'End interview' }).click()
    await page.getByRole('dialog').getByRole('button', { name: 'End interview' }).click()
    await expect(stage(page)).toBeHidden()
    await expect(page.getByRole('button', { name: collapsed ? 'Expand sidebar' : 'Collapse sidebar' })).toBeVisible()
  })
}

test('the candidate voice choice opens Signals before a panelist marks a question', async ({ page }) => {
  await openCall(page, { seat: 'panel', voiceChecks: true })
  await page.getByRole('tab', { name: 'Signals' }).click({ timeout: 3000 })
  await expect(page.getByRole('button', { name: 'Mark question asked' })).toBeVisible()
  await expect(page.getByRole('button', { name: 'Live segment done' })).toBeVisible()
})

test('the narrow Guide drawer leaves all control-bar buttons reachable', async ({ page }) => {
  await openCall(page, { viewport: NARROW_DESKTOP })
  const bar = controlBar(page)
  await bar.getByRole('button', { name: 'Guide', exact: true }).click()
  const panel = page.getByRole('region', { name: 'Call panels' })
  // The drawer slides in from its edge; measure where it comes to rest.
  await panel.evaluate(element => Promise.all(element.getAnimations().map(animation => animation.finished)))
  const drawer = (await panel.boundingBox())!
  const video = (await stage(page).boundingBox())!
  expect(drawer.x).toBeLessThan(video.x + video.width)
  expect(drawer.y + drawer.height).toBeLessThanOrEqual((await bar.boundingBox())!.y + 1)
})

for (const theme of ['light', 'dark'] as const) {
  for (const viewport of [VIEWPORTS.phone, VIEWPORTS['small phone'], VIEWPORTS.desktop]) {
    test(`the stage shows each device's audio state at ${viewport.width} in ${theme}`, async ({ page }) => {
      await openCall(page, { people: 4, theme, viewport })
      const tiles = stage(page).getByRole('article')
      const tile = (name: string) => tiles.filter({ hasText: name })
      await expect(tile('Amara Okafor').getByRole('img', { name: 'Mic Off', exact: true })).toBeVisible()
      await expect(tiles.getByRole('img', { name: 'Mic Off', exact: true })).toHaveCount(1)
      const speaker = tile('Kenji Watanabe')
      await expect(speaker).toHaveCSS('outline-style', 'solid')
      await expect(speaker).toHaveCSS('outline-width', '2px')
      for (const name of ['Jordan Ellis', 'Amara Okafor', 'Priya Raman']) {
        await expect(tile(name)).toHaveCSS('outline-style', 'none')
        if (viewport.width < 400) {
          expect((await speaker.boundingBox())!.height).toBeGreaterThan(2 * (await tile(name).boundingBox())!.height)
        }
      }
    })
  }
}

test('a phone follows a change of speaker and returns to the first remote in silence', async ({ page }) => {
  await openCall(page, { people: 4, viewport: VIEWPORTS.phone })
  const tiles = stage(page).getByRole('article')
  const local = tiles.filter({ hasText: 'Priya Raman' })
  const remote = tiles.filter({ hasText: 'Jordan Ellis' })
  const setAudio = (id: string, micOn: boolean, speaking: boolean) =>
    page.evaluate(([id, micOn, speaking]) => {
      const fixture = (window as unknown as { callFixture: { setAudio(id: string, micOn: boolean, speaking: boolean): void } }).callFixture
      fixture.setAudio(id, micOn, speaking)
    }, [id, micOn, speaking] as const)
  await setAudio('node-4', true, false)
  await setAudio('self', true, true)
  await expect(local).toHaveCSS('outline-style', 'solid')
  expect((await local.boundingBox())!.height).toBeGreaterThan(2 * (await remote.boundingBox())!.height)
  await setAudio('self', false, false)
  await expect(local.getByRole('img', { name: 'Mic Off', exact: true })).toBeVisible()
  await expect(local).toHaveCSS('outline-style', 'none')
  expect((await remote.boundingBox())!.height).toBeGreaterThan(2 * (await local.boundingBox())!.height)
})

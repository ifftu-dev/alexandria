import { expect, test, type Locator, type Page } from '@playwright/test'
import { callRecord, controlBar, openCall, stage, VIEWPORTS } from './callFixture'

// The candidate's side of an interview and open tutoring, both on the
// tutoring call screen inside the call shell.

async function bounds(element: Locator) {
  const box = await element.boundingBox()
  expect(box).not.toBeNull()
  return box!
}

const panelHost = (page: Page) => page.getByRole('region', { name: 'Call panels' })

// The candidate's bar trades captions for the agenda on a phone (captions
// move under More); tutoring keeps captions on the bar.
const SEATS = {
  candidate: {
    tabs: ['Agenda', 'Transcript', 'Chat', 'People'],
    phone: ['Mute microphone', 'Turn camera off', 'Agenda', 'Chat', 'Leave'],
    desktop: ['Mute microphone', 'Turn camera off', 'Share screen', 'Captions', 'Agenda', 'Chat', 'Leave'],
  },
  tutoring: {
    tabs: ['Chat', 'People', 'Invite'],
    phone: ['Mute microphone', 'Turn camera off', 'Captions', 'Chat', 'Leave'],
    desktop: ['Mute microphone', 'Turn camera off', 'Share screen', 'Captions', 'Chat', 'Leave'],
  },
} as const

// Within the call (the app's own navigation around it names Live Tutoring).
const TUTORING_WORDS = [/Share the invite/, /Session Ended/i, /not in this session/, /Tutoring/, /Session Chat/, /Lobby/]

for (const [seat, { tabs, phone: phoneBar, desktop: desktopBar }] of Object.entries(SEATS) as [keyof typeof SEATS, typeof SEATS[keyof typeof SEATS]][]) {
  for (const theme of ['light', 'dark'] as const) {
    for (const [size, viewport] of Object.entries(VIEWPORTS)) {
      test(`the ${seat}'s call in the shell (${size}, ${theme})`, async ({ page }) => {
        const fixture = await openCall(page, { seat, theme, viewport })
        const phone = viewport.width < 1024
        expect((await bounds(stage(page))).height).toBeGreaterThanOrEqual(120)

        const bar = controlBar(page)
        const barBox = await bounds(bar)
        expect(barBox.x).toBeGreaterThanOrEqual(0)
        expect(barBox.y).toBeGreaterThanOrEqual(0)
        expect(barBox.x + barBox.width).toBeLessThanOrEqual(viewport.width + 0.5)
        expect(barBox.y + barBox.height).toBeLessThanOrEqual(viewport.height + 0.5)
        const names = phone ? phoneBar : desktopBar
        await expect(bar.getByRole('button')).toHaveCount(names.length)
        for (const name of names) {
          const button = await bounds(bar.getByRole('button', { name, exact: true }))
          expect(button.width).toBeGreaterThanOrEqual(phone ? 48 : 44)
          expect(button.height).toBeGreaterThanOrEqual(phone ? 48 : 44)
        }
        await expect(page.getByRole('button', { name: 'Leave', exact: true })).toHaveCount(1)
        await expect(page.getByRole('button', { name: 'Share screen' })).toHaveCount(phone ? 0 : 1)

        // No panel until one is opened.
        await expect(panelHost(page)).toHaveCount(0)
        await bar.getByRole('button', { name: 'Chat', exact: true }).click()
        const panel = panelHost(page)
        await expect(panel.getByRole('heading', { name: 'Everyone in this call' })).toBeVisible()
        await expect(panel.getByRole('tab')).toHaveText([...tabs])
        const panelBox = await bounds(panel)
        const stageBox = await bounds(stage(page))
        if (phone) {
          // A bottom sheet: full width, between the stage and the control bar.
          expect(panelBox.width).toBeCloseTo(viewport.width, 0)
          expect(panelBox.y).toBeGreaterThanOrEqual(stageBox.y + stageBox.height - 1)
          expect(panelBox.y + panelBox.height).toBeLessThanOrEqual((await bounds(bar)).y + 1)
        } else {
          // Beside the stage, never over it.
          expect(stageBox.x + stageBox.width).toBeLessThanOrEqual(panelBox.x + 1)
        }
        await panel.getByRole('textbox').fill('Hello from the fixture')
        await panel.getByRole('button', { name: 'Send', exact: true }).click()
        expect(await callRecord(page)).toMatchObject({ media: [], forbidden: [] })
        expect(fixture.offOrigin()).toEqual([])
      })
    }
  }
}

test('the candidate sees no interviewer surface, no diagnostics and no tutoring wording', async ({ page }) => {
  await openCall(page, { seat: 'candidate', checks: true })
  await expect(page.getByRole('heading', { name: 'Backend engineer at Fixture Labs' })).toBeVisible()
  // The candidate's Transcript tab shows only their own choice; the
  // interviewer's surfaces stay out.
  for (const name of ['Guide', 'Notes', 'Signals', 'Scorecard', 'Write scorecard']) {
    await expect(page.getByRole('button', { name, exact: true })).toHaveCount(0)
    await expect(page.getByRole('tab', { name, exact: true })).toHaveCount(0)
  }
  await expect(page.getByRole('button', { name: 'Invite', exact: true })).toHaveCount(0)
  await page.getByRole('button', { name: 'More', exact: true }).click()
  await expect(page.getByRole('button', { name: 'Devices', exact: true })).toBeVisible()
  for (const name of ['Connection details', 'Sentinel live state']) {
    await expect(page.getByRole('button', { name, exact: true })).toHaveCount(0)
  }
  await page.keyboard.press('Escape')
  for (const words of TUTORING_WORDS) await expect(page.getByRole('main').getByText(words)).toHaveCount(0)

  await page.getByRole('button', { name: 'Checks on', exact: true }).click()
  const explanation = page.getByRole('dialog', { name: 'What is running' })
  await expect(explanation).toBeVisible()
  await expect(explanation.getByText('Integrity check on')).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(explanation).toBeHidden()
})

test('the candidate alone in the call is waiting for the panel, not told to share an invite', async ({ page }) => {
  await openCall(page, { seat: 'candidate', people: 1 })
  await expect(page.getByText('Waiting for the panel to join…')).toBeVisible()
  for (const words of TUTORING_WORDS) await expect(page.getByRole('main').getByText(words)).toHaveCount(0)
})

test('open tutoring keeps its invite and the interview seats have none', async ({ page }) => {
  await openCall(page, { seat: 'tutoring' })
  await page.getByRole('button', { name: 'Invite', exact: true }).click()
  const panel = panelHost(page)
  await expect(panel.getByRole('tab', { name: 'Invite', selected: true })).toBeVisible()
  await expect(panel.getByRole('button', { name: 'Copy Invite' })).toBeVisible()
  await expect(panel.getByRole('button', { name: 'Show QR code to invite' })).toBeVisible()
  await page.getByRole('button', { name: 'More', exact: true }).click()
  await expect(page.getByRole('button', { name: 'Connection details', exact: true })).toBeVisible()
  for (const seat of ['candidate', 'own', 'panel'] as const) {
    await openCall(page, { seat })
    await expect(page.getByRole('button', { name: 'Invite', exact: true })).toHaveCount(0)
    await expect(page.getByRole('tab', { name: 'Invite', exact: true })).toHaveCount(0)
  }
})

for (const how of ['the panel ends the room', 'the candidate leaves'] as const) {
  test(`the candidate sees a closing card when ${how}`, async ({ page }) => {
    await openCall(page, { seat: 'candidate' })
    if (how === 'the panel ends the room') {
      await page.evaluate(() => (window as unknown as { callFixture: { endRoom: () => void } }).callFixture.endRoom())
    } else {
      await controlBar(page).getByRole('button', { name: 'Leave', exact: true }).click()
      await page.getByRole('dialog', { name: 'Leave the call?' }).getByRole('button', { name: 'Leave call' }).click()
    }
    const card = page.getByRole('main').getByRole('heading', { name: 'The interview has ended' })
    await expect(card).toBeVisible()
    await expect(stage(page)).toHaveCount(0)
    await expect(page.getByText('Nothing was shared with the organisation from this device.')).toBeVisible()
    await expect(page.getByText('When Fixture Labs replies, their answer appears in Settings under Organisations.')).toBeVisible()
    // It stays here rather than returning to the waiting room.
    await expect(page.getByText('Waiting for the panel to open the room')).toHaveCount(0)
    for (const words of TUTORING_WORDS) await expect(page.getByRole('main').getByText(words)).toHaveCount(0)
  })
}

for (const checks of [false, true]) {
  test(`leaving the minimized candidate call opens its closing card with checks ${checks}`, async ({ page }) => {
    await openCall(page, { seat: 'candidate', checks })
    await page.evaluate(() => (window as unknown as { callFixture: { navigate: (path: string) => Promise<void> } }).callFixture.navigate('/elsewhere'))
    await page.getByTestId('mini-call').getByRole('button', { name: 'Leave', exact: true }).click()
    await expect(page.getByRole('heading', { name: 'The interview has ended' })).toBeVisible()
  })
}

test('after the integrity check the closing card shows what was shared', async ({ page }) => {
  await openCall(page, { seat: 'candidate', checks: true })
  await page.evaluate(() => (window as unknown as { callFixture: { endRoom: () => void } }).callFixture.endRoom())
  const shared = page.getByTestId('integrity-shared')
  await expect(shared.getByRole('heading', { name: 'What you shared with Fixture Labs' })).toBeVisible()
  await expect(shared.getByText('Clear · 96 / 100')).toBeVisible()
  await expect(page.getByText('Nothing was shared with the organisation from this device.')).toHaveCount(0)
})

/** Press a control from the keyboard (WebKit does not focus a clicked button). */
async function press(control: Locator) {
  await control.focus()
  await control.press('Enter')
}

/** Open a dialog by pressing `openers` in turn, then check its role, focus containment, Escape and the focus it returns. */
async function checkDialog(page: Page, name: string, openers: Locator[], returnsTo: Locator) {
  for (const opener of openers) await press(opener)
  const dialog = page.getByRole('dialog', { name })
  await expect(dialog).toBeVisible()
  await expect.poll(() => dialog.evaluate(element => element.contains(document.activeElement))).toBe(true)
  for (let i = 0; i < 6; i++) {
    await page.keyboard.press('Tab')
    expect(await dialog.evaluate(element => element.contains(document.activeElement))).toBe(true)
  }
  await page.keyboard.press('Shift+Tab')
  expect(await dialog.evaluate(element => element.contains(document.activeElement))).toBe(true)
  await page.keyboard.press('Escape')
  await expect(dialog).toBeHidden()
  await expect(returnsTo).toBeFocused()
}

test('the call screen\'s dialogs are real dialogs', async ({ page }) => {
  await openCall(page, { seat: 'tutoring' })
  const bar = controlBar(page)
  const leave = bar.getByRole('button', { name: 'Leave', exact: true })
  await checkDialog(page, 'Leave the call?', [leave], leave)
  const captions = bar.getByRole('button', { name: 'Captions', exact: true })
  await checkDialog(page, 'Share live captions?', [captions], captions)
  const more = page.getByRole('button', { name: 'More', exact: true })
  await checkDialog(page, 'Devices', [more, page.getByRole('button', { name: 'Devices', exact: true })], more)
  await checkDialog(page, 'Live diagnostics', [more, page.getByRole('button', { name: 'Connection details', exact: true })], more)
  await press(page.getByRole('button', { name: 'Invite', exact: true }))
  const qr = panelHost(page).getByRole('button', { name: 'Show QR code to invite' })
  await checkDialog(page, 'Scan to join', [qr], qr)
  // Without clipboard access the invite is shown to copy by hand.
  await page.evaluate(() => Object.defineProperty(navigator, 'clipboard', { configurable: true, value: { writeText: () => Promise.reject(new Error('denied')) } }))
  const copy = panelHost(page).getByRole('button', { name: 'Copy Invite' })
  await checkDialog(page, 'Invite', [copy], copy)
})

test('the candidate\'s checks explanation is a real dialog', async ({ page }) => {
  await openCall(page, { seat: 'candidate', checks: true })
  const chip = page.getByRole('button', { name: 'Checks on', exact: true })
  await checkDialog(page, 'What is running', [chip], chip)
})

for (const seat of ['candidate', 'tutoring'] as const) {
  test(`the mini call window speaks for the ${seat} call and fits a thumb at 390 pixels`, async ({ page }) => {
    await openCall(page, { seat, viewport: VIEWPORTS.phone })
    await page.evaluate(() => (window as unknown as { callFixture: { navigate: (path: string) => Promise<void> } }).callFixture.navigate('/elsewhere'))
    const mini = page.getByTestId('mini-call')
    await expect(mini).toBeVisible()
    if (seat === 'candidate') {
      await expect(mini.getByRole('img', { name: 'Interview preview' })).toBeVisible()
      await expect(mini.getByText(/Tutoring/)).toHaveCount(0)
    } else {
      await expect(mini.getByRole('img', { name: 'Tutoring preview' })).toBeVisible()
    }
    for (const button of await mini.getByRole('button').all()) {
      const box = await bounds(button)
      expect(box.height).toBeGreaterThanOrEqual(44)
      expect(box.width).toBeGreaterThanOrEqual(44)
    }
  })
}

for (const seat of ['candidate', 'tutoring'] as const) {
  for (const theme of ['light', 'dark'] as const) {
    for (const viewport of [VIEWPORTS.phone, VIEWPORTS.desktop]) {
      test(`the ${seat}'s stage shows each device's audio state at ${viewport.width} in ${theme}`, async ({ page }) => {
        await openCall(page, { seat, people: 4, theme, viewport })
        const tiles = stage(page).getByRole('article')
        const tile = (name: string) => tiles.filter({ hasText: name })
        // Amara's device says muted; Jordan's has not announced.
        await expect(tile('Amara Okafor').getByRole('img', { name: 'Mic Off', exact: true })).toBeVisible()
        await expect(tiles.getByRole('img', { name: 'Mic Off', exact: true })).toHaveCount(1)
        const speaker = tile('Kenji Watanabe')
        await expect(speaker).toHaveCSS('outline-style', 'solid')
        for (const name of ['Jordan Ellis', 'Amara Okafor', 'Priya Raman']) {
          await expect(tile(name)).toHaveCSS('outline-style', 'none')
          if (viewport.width < 1024) {
            expect((await bounds(speaker)).height).toBeGreaterThan(2 * (await bounds(tile(name))).height)
          }
        }
      })
    }
  }
}

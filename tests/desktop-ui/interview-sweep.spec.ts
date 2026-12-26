import { expect, test, type Page } from '@playwright/test'
import { callRecord, controlBar, DESKTOP, NARROW_DESKTOP, openCall, PHONE } from './callFixture'
import { expectDialogStandsOff } from './dialogElevation'
import urInterviews from '../../src/locales/ur/interviews.json' with { type: 'json' }

// Removing tooltip titles while measuring forces the browser's accessible-name
// algorithm to use the same label a keyboard or touch user can find.
async function auditButtons(page: Page, minSize = 44, scopeSelector = 'body') {
  const buttons = page.locator(scopeSelector).locator('button:visible, [role="button"]:visible')
  // A button still springing back from its press is drawn a little small: measure it at rest.
  await expect.poll(() => buttons.evaluateAll(elements =>
    elements.filter(el => el.getAnimations().some(animation => animation instanceof CSSTransition)).length)).toBe(0)
  const sizes = await buttons.evaluateAll(elements => elements.map(el => {
    const box = el.getBoundingClientRect()
    return { width: box.width, height: box.height, text: el.textContent?.trim() }
  }))
  expect(sizes.length).toBeGreaterThan(0)
  expect(sizes.filter(box => Math.min(box.width, box.height) < minSize)).toEqual([])

  const titles = await buttons.evaluateAll(elements => elements.map(el => {
    const title = el.getAttribute('title')
    el.removeAttribute('title')
    return title
  }))
  try {
    // Some buttons implement tab, radio or switch semantics.
    for (const role of ['button', 'tab', 'radio', 'switch'] as const) {
      await expect(buttons.and(page.getByRole(role, { name: '', exact: true }))).toHaveCount(0)
    }
  } finally {
    await buttons.evaluateAll((elements, saved) => elements.forEach((el, i) => {
      const title = saved[i]
      if (title) el.setAttribute('title', title)
    }), titles)
  }
}

/**
 * Audit every visible text node inside `scopeSelector`: computed `fontSize` must be >= 12px.
 */
async function auditMinFontSize(page: Page, minPx = 12, scopeSelector = 'body') {
  const issues = await page.evaluate(({ min, scope }) => {
    const container = document.querySelector(scope)
    if (!container) return [`missing scope ${scope}`]
    const problems: string[] = []
    const walker = document.createTreeWalker(container, NodeFilter.SHOW_TEXT)
    let node: Node | null
    while ((node = walker.nextNode())) {
      const text = node.textContent?.trim()
      if (!text) continue
      const el = node.parentElement
      if (!el) continue
      if (el.closest('.sr-only, [aria-hidden="true"]')) continue
      const style = getComputedStyle(el)
      if (style.display === 'none' || style.visibility === 'hidden' || Number(style.opacity) === 0) continue
      const rect = el.getBoundingClientRect()
      if (rect.width <= 1 && rect.height <= 1) continue
      const size = Number.parseFloat(style.fontSize)
      if (Number.isFinite(size) && size < min - 0.1) {
        problems.push(`small text (${size.toFixed(2)}px < ${min}px): "${text.slice(0, 40)}" in <${el.tagName.toLowerCase()} class="${el.className}">`)
      }
    }
    return problems
  }, { min: minPx, scope: scopeSelector })
  expect(issues, `font-size audit (${scopeSelector}, min ${minPx}px)`).toEqual([])
}

async function checkDarkDialog(page: Page, name: string) {
  const dialog = page.getByRole('dialog', { name })
  await expect(dialog).toBeVisible()
  await expect(page.locator('[data-backdrop]')).not.toHaveClass(/modal-surface-enter-/)
  if (page.viewportSize()!.width <= PHONE.width) {
    await auditButtons(page, 44, '[role="dialog"]')
    await auditMinFontSize(page, 12, '[role="dialog"]')
  }
  await expectDialogStandsOff(page, dialog, 'dark')
  await page.keyboard.press('Escape')
  await expect(page.locator('[data-backdrop]')).toHaveCount(0)
}

// ── Touch target sizes, >=12px text and accessible names at 390×844 ─────────

for (const seat of ['own', 'panel', 'candidate', 'tutoring'] as const) {
  test(`call (${seat}) at 390x844: named >=44px buttons (>=48px bar) and >=12px text`, async ({ page }) => {
    test.slow()
    await openCall(page, { seat, people: 4, transcript: 6, voiceChecks: seat === 'panel', checks: seat === 'candidate', viewport: PHONE })
    await auditButtons(page, 48, '[data-testid="call-controls"]')
    await auditButtons(page, 44)
    await auditMinFontSize(page, 12)

    // Open More menu if present and audit its items.
    const more = page.getByRole('button', { name: 'More', exact: true })
    if (await more.count()) {
      await more.click()
      await auditButtons(page, 44)
      await auditMinFontSize(page, 12)
      await page.keyboard.press('Escape')
    }

    // Open panel and sweep every tab available for this seat.
    await controlBar(page).getByRole('button', { name: 'Chat', exact: true }).click()
    const panel = page.getByRole('region', { name: 'Call panels' })
    await expect(panel).toBeVisible()
    const tabCount = await panel.getByRole('tab').count()
    for (let i = 0; i < tabCount; i++) {
      await panel.getByRole('tab').nth(i).click()
      await auditButtons(page, 44)
      await auditMinFontSize(page, 12)
    }

    // Navigate away to show the mini call window (TutoringPiP) and audit it too.
    await page.evaluate(() => (window as unknown as { callFixture: { navigate: (path: string) => Promise<void> } }).callFixture.navigate('/elsewhere'))
    const mini = page.getByTestId('mini-call')
    await expect(mini).toBeVisible()
    await auditButtons(page, 44, '[data-testid="mini-call"]')
    await auditMinFontSize(page, 12, '[data-testid="mini-call"]')
    expect(await callRecord(page)).toMatchObject({ forbidden: [], media: [] })
  })
}

for (const seat of ['own', 'panel', 'candidate'] as const) {
  test(`lobby (${seat}) at 390x844: named >=44px buttons and >=12px text`, async ({ page }) => {
    await page.setViewportSize(PHONE)
    await page.goto(`/tests/desktop-ui/?screen=call&lobby=1&seat=${seat}`)
    await expect(page.getByTestId('lobby-preview')).toBeVisible({ timeout: 15_000 })
    await auditButtons(page, 44)
    await auditMinFontSize(page, 12)
  })
}

for (const mode of ['panel', 'own'] as const) {
  test(`review (${mode}) at 390x844: named >=44px buttons and >=12px text`, async ({ page }) => {
    await page.setViewportSize(PHONE)
    await page.goto(`/tests/desktop-ui/?screen=interview-review&mode=${mode}`)
    await expect(page.getByRole('heading', { name: 'Engineering Manager · Demo Learner' })).toBeVisible({ timeout: 20_000 })
    const tablist = page.getByRole('tablist', { name: 'Review sections' })
    const count = await tablist.getByRole('tab').count()
    for (let i = 0; i < count; i++) {
      await tablist.getByRole('tab').nth(i).click()
      await auditButtons(page, 44, 'main')
      await auditMinFontSize(page, 12, 'main')
    }
  })
}

// ── Right-to-left (Urdu) ────────────────────────────────────────────────────

test('Urdu locale at 1100x800: call back chevron mirrors', async ({ page }) => {
  await openCall(page, { seat: 'panel', viewport: NARROW_DESKTOP, locale: 'ur' })
  await expect(page.locator('html')).toHaveAttribute('dir', 'rtl')
  await expect(page.locator('html')).toHaveAttribute('lang', 'ur')

  // Verify the back button is translated into Urdu (not English fallback) and its chevron is mirrored.
  const backLabel = urInterviews.session.back
  expect(backLabel).not.toBe('Back to interviews')
  const backButton = page.getByRole('button', { name: backLabel, exact: true })
  await expect(backButton).toBeVisible()
  const chevronMirrored = await backButton.locator('svg').evaluate(el => {
    const css = getComputedStyle(el)
    return css.rotate === '180deg' || /^matrix\(-1,\s*-?0(\.\d+e-\d+)?,\s*-?0(\.\d+e-\d+)?,\s*-1,\s*0,\s*0\)$/.test(css.transform)
  })
  expect(chevronMirrored).toBe(true)
})

test('Urdu locale at 390x844: bottom sheet and chat stay inside the viewport', async ({ page }) => {
  await openCall(page, { seat: 'own', viewport: PHONE, locale: 'ur' })
  await expect(page.locator('html')).toHaveAttribute('dir', 'rtl')

  await controlBar(page).getByRole('button', { name: urInterviews.shell.panel.chat, exact: true }).click()
  const panel = page.getByRole('region', { name: urInterviews.shell.panels })
  await expect(panel).toBeVisible()
  await expect(panel.getByRole('heading', { name: urInterviews.shell.chatAudience })).toBeVisible()

  const panelBox = (await panel.boundingBox())!
  expect(panelBox.x).toBeGreaterThanOrEqual(-0.5)
  expect(panelBox.y).toBeGreaterThanOrEqual(0)
  expect(panelBox.x + panelBox.width).toBeLessThanOrEqual(PHONE.width + 0.5)
  expect(panelBox.y + panelBox.height).toBeLessThanOrEqual(PHONE.height + 0.5)

  const input = panel.getByRole('textbox')
  const inputBox = (await input.boundingBox())!
  expect(inputBox.x).toBeGreaterThanOrEqual(0)
  expect(inputBox.x + inputBox.width).toBeLessThanOrEqual(PHONE.width + 0.5)

  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)
  expect(overflow).toBeLessThanOrEqual(1)
})

test('Urdu locale on review mirrors the back chevron', async ({ page }) => {
  await page.setViewportSize(PHONE)
  await page.goto('/tests/desktop-ui/?screen=interview-review&locale=ur')
  await expect(page.locator('html')).toHaveAttribute('dir', 'rtl')
  const backButton = page.getByTestId('review-back')
  await expect(backButton).toBeVisible({ timeout: 20_000 })
  const chevronMirrored = await backButton.locator('svg').evaluate(el => {
    const css = getComputedStyle(el)
    return css.rotate === '180deg' || /^matrix\(-1,\s*-?0(\.\d+e-\d+)?,\s*-?0(\.\d+e-\d+)?,\s*-1,\s*0,\s*0\)$/.test(css.transform)
  })
  expect(chevronMirrored).toBe(true)
})

// ── Dark mode across every interview screen and dialog ──────────────────────

test('dark mode: interviewer call dialogs stand off the page', async ({ page }) => {
  test.slow()
  await openCall(page, { seat: 'panel', theme: 'dark', viewport: PHONE })
  await expect(page.locator('html')).toHaveClass(/\bdark\b/)

  // End interview confirmation dialog
  await controlBar(page).getByRole('button', { name: 'End interview', exact: true }).click()
  await checkDarkDialog(page, 'End this interview?')

  // More -> Your choices, Devices, Connection details, Sentinel live state
  for (const [menuItem, dialogTitle] of [
    ['Your choices', 'Your choices'],
    ['Devices', 'Devices'],
    ['Connection details', 'Live diagnostics'],
    ['Sentinel live state', 'Sentinel live state'],
  ] as const) {
    await page.getByRole('button', { name: 'More', exact: true }).click()
    await page.getByRole('button', { name: menuItem, exact: true }).click()
    await checkDarkDialog(page, dialogTitle)
  }
})

test('dark mode: candidate call dialogs stand off the page', async ({ page }) => {
  await openCall(page, { seat: 'candidate', checks: true, theme: 'dark', viewport: PHONE })
  await expect(page.locator('html')).toHaveClass(/\bdark\b/)

  await page.getByRole('button', { name: 'Checks on', exact: true }).click()
  await checkDarkDialog(page, 'What is running')

  // On a phone the candidate's bar holds the agenda; captions are under More.
  await page.getByRole('button', { name: 'More', exact: true }).click()
  await page.getByRole('button', { name: 'Captions', exact: true }).click()
  await checkDarkDialog(page, 'Share live captions?')

  await controlBar(page).getByRole('button', { name: 'Leave', exact: true }).click()
  await checkDarkDialog(page, 'Leave the call?')
})

test('dark mode: lobby, interviewer list dialogs, candidate interviews and review render cleanly', async ({ page }) => {
  test.slow()
  // Lobby phone devices sheet in dark mode
  await page.setViewportSize(PHONE)
  await page.goto('/tests/desktop-ui/?screen=call&lobby=1&seat=own&theme=dark')
  await expect(page.locator('html')).toHaveClass(/\bdark\b/)
  await page.getByRole('button', { name: 'Devices', exact: true }).click()
  await checkDarkDialog(page, 'Devices')

  // Interviewer list create & delete dialogs in dark mode
  await page.setViewportSize(DESKTOP)
  await page.goto('/tests/desktop-ui/?screen=interviewer-list&theme=dark')
  await expect(page.getByRole('heading', { level: 1, name: 'Interview assistant' })).toBeVisible()
  await page.getByRole('button', { name: 'New interview' }).click()
  await checkDarkDialog(page, 'Prepare an interview')

  await page.getByRole('button', { name: 'Delete Frontend architecture' }).click()
  await checkDarkDialog(page, 'Delete interview data?')

  // Candidate interviews page in dark mode
  await page.goto('/tests/desktop-ui/?screen=candidate-interviews&theme=dark')
  await expect(page.getByRole('heading', { level: 1, name: 'Interviews' })).toBeVisible()
  await expect(page.locator('html')).toHaveClass(/\bdark\b/)
  expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(1)

  // Review page in dark mode
  await page.goto('/tests/desktop-ui/?screen=interview-review&theme=dark')
  await expect(page.getByRole('heading', { name: 'Engineering Manager · Demo Learner' })).toBeVisible({ timeout: 20_000 })
  await expect(page.locator('html')).toHaveClass(/\bdark\b/)
  expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(1)
})

for (const [seat, title] of [['panel', 'Audio devices'], ['candidate', 'Sound Devices']] as const) {
  test(`dark mode: the ${seat} iOS sound picker uses the fixture devices`, async ({ page }) => {
    await page.setViewportSize(PHONE)
    await page.goto(`/tests/desktop-ui/?screen=call&seat=${seat}&platform=ios&theme=dark`)
    await page.getByRole('button', { name: 'More', exact: true }).click()
    await page.getByTestId('call-devices').click()
    await expect(page.getByRole('dialog').getByRole('option', { name: /Fixture microphone/ })).toBeAttached()
    await checkDarkDialog(page, title)
    expect(await callRecord(page)).toMatchObject({ forbidden: [], media: [] })
  })
}

test('dark mode: tutoring QR and manual invite dialogs fit a phone', async ({ page }) => {
  await openCall(page, { seat: 'tutoring', theme: 'dark', viewport: PHONE })
  await page.getByRole('button', { name: 'Invite', exact: true }).click()
  const panel = page.getByRole('region', { name: 'Call panels' })
  await panel.getByRole('button', { name: 'Show QR code to invite' }).click()
  await checkDarkDialog(page, 'Scan to join')
  await page.evaluate(() => Object.defineProperty(navigator, 'clipboard', {
    configurable: true, value: { writeText: () => Promise.reject(new Error('Fixture clipboard unavailable')) },
  }))
  await panel.getByRole('button', { name: 'Copy Invite' }).click()
  await checkDarkDialog(page, 'Invite')
  expect(await callRecord(page)).toMatchObject({ forbidden: [], media: [] })
})

import { expect, test, type Locator, type Page } from '@playwright/test'
import { THEMES, horizontalOverflow, navigateShell, openShell } from './appShellHelpers'

// Online status dots: the Settings card (own and supervised), the learner and
// guardian tour stops, the child page's Privacy tab, and the dots beside
// classroom members in each last-seen format. Fixture people were last on
// screen a set number of minutes before Sunday 20 Dec 2026, 14:47 UTC
// (presenceBackend.ts).

const PHONE = { width: 360, height: 780 }
const DESKTOP = { width: 1280, height: 860 }
const ROOM = '/classrooms/classroom-fixture'
const CHILD = '/guardian/child/link-fixture'

test.use({ timezoneId: 'UTC' })
test.beforeEach(async ({ page }) => {
  await page.clock.setFixedTime(new Date('2026-12-20T14:47:00Z'))
})

/** With PRESENCE_SHOTS set, keep a screenshot of each state there. */
async function shot(page: Page, name: string) {
  const dir = process.env.PRESENCE_SHOTS
  if (dir) await page.screenshot({ path: `${dir}/${name}.png` })
}

async function settingsCard(page: Page, extra = '', viewport = DESKTOP, theme: 'light' | 'dark' = 'light') {
  await openShell(page, '/settings/security', { viewport, theme, extra })
  const card = page.getByTestId('presence-settings')
  await card.scrollIntoViewIfNeeded()
  await expect(card).toBeVisible()
  return card
}

for (const theme of THEMES) for (const [size, viewport] of [['desktop', DESKTOP], ['phone', PHONE]] as const) {
  test(`own online status choices change what others see (${size}, ${theme})`, async ({ page }) => {
    const card = await settingsCard(page, '', viewport, theme)
    await expect(card).toHaveAttribute('data-variant', 'self')
    const legend = card.getByTestId('presence-legend')
    await expect(legend).toContainText('Open now')
    await expect(legend).toContainText('Seen 15 min ago')
    await expect(legend).toContainText('Seen today')
    await expect(card.getByTestId('presence-audience-shared')).toContainText('Recommended')
    await expect(card.getByTestId('presence-audience-shared').getByRole('radio')).toBeChecked()
    await expect(card.getByTestId('presence-format-exact')).toContainText('Seen at 2:32 PM')
    await expect(card.getByTestId('presence-format-exact')).toContainText('Seen Dec 12')
    await expect(card.getByTestId('presence-format-roughly')).toContainText('No dot')
    await shot(page, `settings-${size}-${theme}`)

    await card.getByTestId('presence-audience-everyone').click()
    await expect(card.getByTestId('presence-audience-everyone').getByRole('radio')).toBeChecked()
    await card.getByTestId('presence-format-exact').click()
    await expect(legend).toContainText('Seen at 2:32 PM')

    // Hiding my last seen: the reciprocity note, and the formats rest.
    await card.getByTestId('presence-hide').click()
    await expect(card.getByTestId('presence-reciprocal')).toContainText('It works both ways')
    await expect(legend).not.toContainText('Seen')
    await expect(card.getByTestId('presence-format-roughly').getByRole('radio')).toBeDisabled()
    await shot(page, `settings-hidden-${size}-${theme}`)

    // Places: off-by-default ones switch on; Reset brings the defaults back.
    await expect(card.getByTestId('presence-place-search').getByRole('checkbox')).not.toBeChecked()
    await card.getByTestId('presence-place-search').click()
    await expect(card.getByTestId('presence-place-search').getByRole('checkbox')).toBeChecked()
    await card.getByRole('button', { name: 'Reset' }).click()
    await expect(card.getByTestId('presence-place-search').getByRole('checkbox')).not.toBeChecked()
    await expect(card.getByRole('button', { name: 'Reset' })).toHaveCount(0)
    expect(await horizontalOverflow(page)).toEqual({ scrollers: [], outside: [] })
  })
}

test('a supervised learner sees their guardian’s choices, locked, and still picks where dots show', async ({ page }) => {
  const card = await settingsCard(page, '&pChild&pChildAudience=guardian&pChildSeen=roughly', PHONE)
  await expect(card).toHaveAttribute('data-variant', 'child')
  const locked = card.getByTestId('presence-child-locked')
  await expect(locked).toContainText('Set by Priya')
  await expect(locked).toContainText('Only Priya can see when you’re on Alexandria.')
  await expect(locked).toContainText('Seen 15 min ago')
  await expect(locked).toContainText('Ask Priya')
  await expect(card.getByRole('radio')).toHaveCount(0)
  await expect(card.getByTestId('presence-place-members').getByRole('checkbox')).toBeChecked()
  await shot(page, 'settings-child-phone')

  await page.goto(page.url().replace('&pChildAudience=guardian&pChildSeen=roughly', ''))
  await expect(page.getByTestId('presence-child-locked')).toContainText('Only Priya can see when you’re on Alexandria.')
  await expect(page.getByTestId('presence-child-locked')).toContainText('Your last seen is hidden.')
})

/** What the backend holds for the online status settings. */
const saved = (page: Page) => page.evaluate(async () => {
  const { invoke } = (window as unknown as { __TAURI_INTERNALS__: { invoke: (command: string) => Promise<{ key: string, current_value: string }[]> } }).__TAURI_INTERNALS__
  return Object.fromEntries((await invoke('list_settings')).filter(entry => entry.key.startsWith('presence.')).map(entry => [entry.key.slice(9), entry.current_value]))
})
const savedChild = (page: Page, linkId: string) => page.evaluate(id =>
  (window as unknown as { __TAURI_INTERNALS__: { invoke: (command: string, args: unknown) => Promise<unknown> } }).__TAURI_INTERNALS__.invoke('presence_child_rules', { linkId: id }), linkId)

/** Accepts the offered tour and walks it to the online status stop. */
async function tourTo(page: Page, stop: RegExp | string): Promise<Locator> {
  await expect(page.getByTestId('tour-layer')).toHaveCount(0)
  await page.getByTestId(/^(tour-offer-start|tour-start-learner)$/).click()
  const card = page.getByTestId('tour-card')
  await expect(card).toBeVisible()
  for (let i = 0; i < 10 && !(await card.getByTestId('presence-tour-panel').isVisible()); i++) await page.getByTestId('tour-next').click()
  await expect(card).toContainText(stop)
  return card
}

for (const [size, viewport] of [['desktop', DESKTOP], ['phone', PHONE]] as const) {
  test(`the learner tour asks for online status choices, filled in with the recommended ones (${size})`, async ({ page }) => {
    await page.setViewportSize(viewport)
    await page.goto('/tests/desktop-ui/?screen=app-layout&call=off&tour=1&covers&started&theme=light&path=/home')
    const card = await tourTo(page, 'Your online dot')
    const panel = card.getByTestId('presence-tour-panel')
    await expect(panel.getByTestId('tour-audience-shared')).toHaveAttribute('aria-checked', 'true')
    await expect(panel.getByTestId('tour-format-roughly')).toHaveAttribute('aria-checked', 'true')
    await expect(panel.getByTestId('presence-tour-sample')).toHaveText('Others see: Seen 15 min ago')
    await expect(panel.getByTestId('tour-place-members')).toHaveAttribute('aria-pressed', 'true')
    await expect(panel.getByTestId('tour-place-search')).toHaveAttribute('aria-pressed', 'false')
    await expect(panel).toContainText('You can change this any time in Settings.')
    const box = (await card.boundingBox())!
    expect(box.x).toBeGreaterThanOrEqual(0)
    expect(box.x + box.width).toBeLessThanOrEqual(viewport.width + 0.5)
    await shot(page, `tour-learner-${size}`)

    await panel.getByTestId('tour-format-exact').click()
    await expect(panel.getByTestId('presence-tour-sample')).toHaveText('Others see: Seen at 2:32 PM')
    await panel.getByTestId('tour-hide').click()
    await expect(panel.getByTestId('presence-tour-sample')).toHaveText('Others see only your green dot.')
    await expect(panel.getByTestId('tour-format-exact')).toBeDisabled()
    await panel.getByTestId('tour-place-search').click()
    await expect(panel.getByTestId('tour-place-search')).toHaveAttribute('aria-pressed', 'true')
    await panel.getByTestId('tour-audience-nobody').click()
    await expect.poll(() => saved(page)).toMatchObject({ audience: 'nobody', last_seen: 'exact', hide_last_seen: 'true', show_in: expect.stringContaining('search') })
  })
}

test('turning the tour down keeps the recommended online status, which Settings still changes', async ({ page }) => {
  await page.setViewportSize(DESKTOP)
  await page.goto('/tests/desktop-ui/?screen=app-layout&call=off&tour=1&covers&started&theme=light&path=/home')
  await expect(page.getByTestId('tour-chooser')).toBeVisible()
  const before = await saved(page)
  await page.getByTestId('tour-dismiss').click()
  // Classmates, teachers and family, roughly; never everyone, never an exact time.
  expect(await saved(page)).toEqual(before)
  expect(before).toMatchObject({ audience: 'shared', last_seen: 'roughly', hide_last_seen: 'false' })
  await navigateShell(page, '/settings/security')
  const card = page.getByTestId('presence-settings')
  await expect(card.getByTestId('presence-audience-shared').getByRole('radio')).toBeChecked()
  await card.getByTestId('presence-audience-nobody').click()
  await expect.poll(() => saved(page)).toMatchObject({ audience: 'nobody' })
})

test('the guardian tour sets one child’s online status', async ({ page }) => {
  await page.setViewportSize(DESKTOP)
  await page.goto('/tests/desktop-ui/?screen=app-layout&call=off&tour=1&tourSeen=learner&mode=guardian&theme=light&path=/guardian')
  const card = await tourTo(page, 'Your children’s online dot')
  const panel = card.getByTestId('presence-tour-panel')
  await expect(panel).toContainText('Who sees Asha’s dot')
  await expect(panel.getByTestId('tour-same-for-all')).toHaveCount(0)
  await expect(panel.getByTestId('tour-child-audience-guardian')).toHaveAttribute('aria-checked', 'true')
  await expect(panel.getByTestId('tour-child-audience-guardian')).toContainText('Recommended')
  await expect(panel.getByTestId('tour-child-seen-hidden')).toHaveAttribute('aria-checked', 'true')
  await expect(panel.getByTestId('presence-tour-sample')).toContainText('No dot once they leave')
  await panel.getByTestId('tour-child-seen-roughly').click()
  await expect(panel.getByTestId('presence-tour-sample')).toHaveText(/Asha · Seen 15 min ago/)
  await expect(panel).toContainText('You can change this any time on each child’s Privacy tab.')
  await expect.poll(() => savedChild(page, 'link-fixture')).toEqual({ audience: 'guardian', last_seen: 'roughly' })
  await shot(page, 'tour-guardian-one')
})

for (const [size, viewport] of [['desktop', DESKTOP], ['phone', PHONE]] as const) {
  test(`the guardian tour sets several children together, or each on their own (${size})`, async ({ page }) => {
    await page.setViewportSize(viewport)
    await page.goto('/tests/desktop-ui/?screen=app-layout&call=off&tour=1&tourSeen=learner&mode=guardian&kids2&theme=dark&path=/guardian')
    const card = await tourTo(page, 'Your children’s online dot')
    const panel = card.getByTestId('presence-tour-panel')
    const same = panel.getByTestId('tour-same-for-all').getByRole('switch')
    await expect(same).toHaveAttribute('aria-checked', 'true')
    await expect(panel).toContainText('Who sees their dot')
    await panel.getByTestId('tour-child-audience-shared').click()
    await shot(page, `tour-guardian-same-${size}`)

    await same.click()
    const rows = panel.getByTestId('tour-per-child')
    await expect(rows.getByRole('listitem')).toHaveCount(2)
    await expect(rows.getByTestId('tour-child-audience').first()).toHaveValue('shared')
    await expect(rows.getByTestId('tour-child-audience').last()).toHaveValue('shared')
    await rows.getByTestId('tour-child-seen').last().selectOption('exact')
    await expect(rows.getByTestId('tour-child-seen').last()).toHaveValue('exact')
    await expect(rows.getByTestId('tour-child-seen').first()).toHaveValue('hidden')
    await expect.poll(() => savedChild(page, 'link-fixture')).toEqual({ audience: 'shared', last_seen: 'hidden' })
    await expect.poll(() => savedChild(page, 'link-fixture-2')).toEqual({ audience: 'shared', last_seen: 'exact' })
    await shot(page, `tour-guardian-each-${size}`)
  })
}

for (const [size, viewport] of [['desktop', DESKTOP], ['phone', PHONE]] as const) {
  test(`the child page shows the child’s dot and sets their online status on the Privacy tab (${size})`, async ({ page }) => {
    await openShell(page, CHILD, { viewport, guardian: true })
    await expect(page.getByTestId('child-presence-line')).toHaveText('Open now')
    const summary = page.getByTestId('child-status-summary')
    await expect(summary).toContainText('Status: Only you · Hidden last seen')
    await summary.click()
    const privacy = page.getByRole('tab', { name: 'Privacy' })
    await expect(privacy).toHaveAttribute('aria-selected', 'true')
    // On a phone the tab row scrolls sideways: the chosen tab comes into view.
    await expect.poll(async () => {
      const box = (await privacy.boundingBox())!
      return box.x >= 0 && box.x + box.width <= viewport.width
    }).toBe(true)
    const card = page.getByTestId('presence-settings')
    await expect(card).toHaveAttribute('data-variant', 'guardian')
    await expect(card).toContainText('Asha’s online status')
    await expect(card.getByTestId('child-seen-hidden')).toContainText('Recommended')
    await expect(card.getByTestId('child-audience-guardian')).toContainText('Recommended')
    await card.getByTestId('child-audience-shared').click()
    await card.getByTestId('child-seen-roughly').click()
    await expect(card.getByTestId('child-seen-sample')).toHaveText(/Others see: Asha · Seen 15 min ago/)
    await expect(summary).toContainText('Status: Classmates, teachers and you · Last seen: Roughly')
    // The phone's tab row scrolls sideways on purpose; nothing else may.
    if (size === 'desktop') expect(await horizontalOverflow(page)).toEqual({ scrollers: [], outside: [] })
    await shot(page, `child-privacy-${size}`)
  })
}

test('the phone tab row brings a tab chosen off screen into view', async ({ page }) => {
  await openShell(page, CHILD, { viewport: PHONE, guardian: true })
  const tabs = page.getByRole('tab')
  await expect(tabs.last()).toHaveText('Privacy')
  await tabs.last().click()
  await expect.poll(async () => (await tabs.last().boundingBox())!.x + (await tabs.last().boundingBox())!.width).toBeLessThanOrEqual(PHONE.width)
  await tabs.first().click()
  await expect.poll(async () => (await tabs.first().boundingBox())!.x).toBeGreaterThanOrEqual(0)
})

const MEMBERS: Record<string, Record<string, string | null>> = {
  roughly: { 'Fixture instructor': 'Open now', 'Tom Lee': 'Seen 15 min ago', 'Asha Rao': 'Open now', 'Ravi Menon': 'Seen today', '@kim': 'Seen this week', 'Meera Iyer': null },
  recently: { 'Fixture instructor': 'Open now', 'Tom Lee': 'Seen recently', 'Ravi Menon': 'Seen recently', '@kim': null, 'Meera Iyer': null },
  exact: { 'Tom Lee': 'Seen at 2:32 PM', 'Ravi Menon': 'Seen at 11:40 AM', '@kim': 'Seen Fri 9:15 AM', 'Meera Iyer': 'Seen Dec 12' },
  hidden: { 'Fixture instructor': 'Open now', 'Asha Rao': 'Open now', 'Tom Lee': null, 'Ravi Menon': null, '@kim': null, 'Meera Iyer': null },
}

for (const theme of THEMES) for (const [format, people] of Object.entries(MEMBERS)) {
  test(`classroom members show their last seen as ${format} (${theme})`, async ({ page }) => {
    const extra = format === 'hidden' ? '&pHide' : `&pFormat=${format}`
    await openShell(page, ROOM, { viewport: DESKTOP, theme, extra })
    const list = page.getByTestId('classroom-desktop-members')
    await expect(list).toBeVisible()
    for (const [name, label] of Object.entries(people)) {
      const row = list.locator('div.flex-col').filter({ hasText: name }).first()
      await expect(row).toBeVisible()
      if (label) await expect(row.getByTestId('presence-label')).toHaveText(label)
      else await expect(row.getByTestId('presence-label')).toHaveCount(0)
    }
    // Chat avatars carry the same dots.
    await expect(page.locator('[data-classroom-message] [data-testid="presence-dot"]').first()).toBeVisible()
    await shot(page, `members-${format}-${theme}`)
  })
}

test('with classroom places turned off, no dots show there', async ({ page }) => {
  await openShell(page, ROOM, { viewport: PHONE, extra: '&presence=off' })
  await expect(page.locator('[data-classroom-message]').first()).toBeVisible()
  await expect(page.getByTestId('presence-dot')).toHaveCount(0)
})

import { expect, test, type Page } from '@playwright/test'

// The sign-in screens: the Alexandria lockup, round wallet tiles, the
// "Peers arriving" sky (one star per connected peer), the motto at the foot of
// the window, and the short setup: about you, look, password, recovery words,
// goals, and linking a child for somebody who guides one.

const sizes = [
  { name: 'phone', width: 360, height: 800 },
  { name: 'desktop', width: 1280, height: 860 },
] as const

async function noSidewaysScroll(page: Page, width: number) {
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width)
}

/** Walks the wizard from the welcome screen to the goals step. */
async function toGoals(page: Page, options: { year?: string, extras?: string[] } = {}) {
  await page.getByRole('button', { name: 'Get started', exact: true }).click()
  await fillYou(page, options)
  await next(page)
  await expect(page.getByRole('heading', { name: 'Make it yours' })).toBeVisible()
  await next(page)
  await expect(page.getByText("There's no automatic cloud backup.")).toBeVisible()
  await expect(page.getByText('There is no password recovery.')).toBeVisible()
  await fillPasswords(page)
  await page.getByRole('button', { name: 'Create wallet', exact: true }).click()
  await expect(page.locator('.onb-words li')).toHaveCount(24)
  await expect(page.getByText('They restore your identity and wallet, not your local files or learning history.')).toBeVisible()
  await expect(page.getByText('Never share your recovery phrase.')).toBeVisible()
  await page.getByRole('button', { name: "I've written it down" }).click()
  await expect(page.locator('.ogs')).toBeVisible()
}

const next = (page: Page) => page.getByRole('button', { name: 'Continue', exact: true }).click()

async function fillYou(page: Page, { year = '1994', extras = [], username = 'asha_rao' }: { year?: string, extras?: string[], username?: string } = {}) {
  await page.getByRole('textbox', { name: 'Your name' }).fill('Asha Rao')
  await page.getByRole('textbox', { name: 'Day', exact: true }).fill('08')
  await page.getByRole('textbox', { name: 'Month', exact: true }).fill('03')
  await page.getByRole('textbox', { name: 'Year', exact: true }).fill(year)
  await page.getByRole('textbox', { name: 'Username' }).fill(username)
  for (const extra of extras) await page.getByRole('checkbox', { name: extra }).click()
}

async function fillPasswords(page: Page) {
  await page.getByRole('textbox', { name: 'Password', exact: true }).fill('correct horse battery')
  await page.getByRole('textbox', { name: 'Confirm password' }).fill('correct horse battery')
}

interface Fixture { calls: { command: string, args: Record<string, unknown> }[], path: () => string }

/** The arguments of every call the setup made to `command`. */
const callsTo = (page: Page, command: string) => page.evaluate((name) =>
  (window as unknown as { onboardingFixture: Fixture }).onboardingFixture.calls.filter((call) => call.command === name).map((call) => call.args), command)

/** Where the setup handed over to the app. */
const expectLanding = (page: Page, path: string) =>
  expect.poll(() => page.evaluate(() => (window as unknown as { onboardingFixture: Fixture }).onboardingFixture.path())).toBe(path)

/** The one `bootstrap_confirm` call the step made. */
async function onlyClaim(page: Page) {
  const claims = await callsTo(page, 'bootstrap_confirm')
  expect(claims).toHaveLength(1)
  return claims[0]!
}

for (const size of sizes) {
  for (const theme of ['light', 'dark'] as const) {
    test(`welcome shows the lockup, wallet wording, the sky and the motto (${size.name}, ${theme})`, async ({ page }) => {
      await page.setViewportSize(size)
      await page.goto(`/tests/desktop-ui/?screen=onboarding&theme=${theme}&peers=6`)
      await expect(page.locator('.brand-lockup')).toContainText('Alexandria')
      await expect(page.locator('.brand-lockup')).toBeInViewport()
      await expect(page.getByRole('heading', { level: 1, name: 'Learn anything. Keep what you earn.' })).toBeInViewport()
      await expect(page.getByText('Free courses, and credentials in a wallet on your device.')).toBeInViewport()
      await expect(page.getByRole('button', { name: 'Get started', exact: true })).toBeInViewport({ ratio: 1 })
      await expect(page.getByRole('button', { name: 'I have a recovery phrase', exact: true })).toBeInViewport({ ratio: 1 })
      await expect(page.locator('.sf-sky')).toHaveAttribute('data-peers', '6')
      await expect(page.locator('.sf-peer:not(.sf-peer--waiting)')).toHaveCount(6)
      const motto = page.getByText('I am, because we all are')
      // On a phone the actions stand where the motto would be.
      if (size.name === 'phone') await expect(motto).toBeHidden()
      else {
        await expect(motto).toBeInViewport()
        const box = await motto.boundingBox()
        expect(box!.y + box!.height).toBeGreaterThan(size.height - 48)
      }
      await noSidewaysScroll(page, size.width)
    })

    test(`wallet picker has the lockup, round tiles and a child label (${size.name}, ${theme})`, async ({ page }) => {
      await page.setViewportSize(size)
      await page.goto(`/tests/desktop-ui/?screen=profiles&existing=many&theme=${theme}&peers=4`)
      await expect(page.locator('.brand-lockup')).toContainText('Alexandria')
      const tiles = page.locator('.wallet-tile')
      await expect(tiles).toHaveCount(3)
      const disc = tiles.first().locator('.wallet-tile__disc')
      await expect(disc).toHaveCSS('border-radius', '50%')
      await expect(tiles.nth(2)).toContainText('Mira')
      await expect(tiles.nth(2)).toContainText(/^.*Child · /)
      await expect(page.getByRole('button', { name: /Add wallet/ })).toContainText('New or restored')
      await expect(page.getByText('I am, because we all are')).toBeVisible()
      // Names stay whole lines, never squeezed under the disc.
      const name = await tiles.first().locator('.wallet-tile__name').boundingBox()
      const discBox = await disc.boundingBox()
      expect(name!.y).toBeGreaterThanOrEqual(discBox!.y + discBox!.height - 1)
      await noSidewaysScroll(page, size.width)
    })
  }
}

test('the sky draws at most 30 stars, 15 on a phone, and placeholders before any peer', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 860 })
  await page.goto('/tests/desktop-ui/?screen=onboarding&peers=40')
  await expect(page.locator('.sf-sky')).toHaveAttribute('data-peers', '30')
  await page.setViewportSize({ width: 360, height: 800 })
  await expect(page.locator('.sf-sky')).toHaveAttribute('data-peers', '15')

  await page.goto('/tests/desktop-ui/?screen=onboarding&peers=0')
  await expect(page.locator('.sf-sky')).toHaveAttribute('data-peers', '0')
  await expect(page.locator('.sf-peer--waiting')).toHaveCount(5)
  await expect(page.locator('.sf-peer--waiting').first()).toHaveCSS('animation-name', 'none')
})

test('stars arrive and twinkle, and hold still under reduced motion', async ({ page }) => {
  await page.goto('/tests/desktop-ui/?screen=onboarding&peers=2')
  await expect(page.locator('.sf-peer').first()).toHaveCSS('animation-name', /^sf-arrive\S*, sf-twinkle/)
  await page.emulateMedia({ reducedMotion: 'reduce' })
  await expect(page.locator('.sf-peer').first()).toHaveCSS('animation-name', 'none')
})

test('setup has five steps and the goals step saves a suggested goal', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 860 })
  await page.goto('/tests/desktop-ui/?screen=onboarding&theme=dark')
  await toGoals(page)
  await expect(page.locator('.onb-progress i')).toHaveCount(5)
  await expect(page.locator('.onb-progress')).toHaveText('Step 5 of 5')
  await expect(page.getByRole('heading', { name: 'Where are you headed, and what do you already know?' })).toBeVisible()
  // The sky belongs to the welcome screen: no star sits behind a form.
  await expect(page.locator('.sf-peer:visible')).toHaveCount(0)

  await page.getByRole('group', { name: 'Goal type' }).getByRole('button', { name: 'Jobs' }).click()
  await page.locator('.ogs-chip--add', { hasText: 'Backend Engineer' }).click()
  await expect(page.getByRole('button', { name: 'Remove Backend Engineer from your goals' })).toBeVisible()
  await expect(page.getByText('1 chosen')).toBeVisible()
  await expect(page.getByRole('button', { name: 'Continue with 1 goal' })).toBeVisible()

  // The goal's badge can be chosen right here, as on Goals.
  await page.getByRole('button', { name: 'Choose a badge for Backend Engineer' }).click()
  const picker = page.getByRole('dialog', { name: 'Choose goal badge' })
  await picker.getByRole('button', { name: 'Pennant variant 1' }).click()
  await picker.getByRole('button', { name: 'Save', exact: true }).click()
  await expect(picker).toBeHidden()
  await expect(page.getByRole('button', { name: 'Choose a badge for Backend Engineer' }).locator('[data-goal-badge]')).toHaveAttribute('data-goal-badge', 'pennant')
})

test('a resume becomes claimed skills with the detected document type', async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 800 })
  await page.goto('/tests/desktop-ui/?screen=onboarding&theme=light')
  await toGoals(page)
  await page.getByRole('button', { name: 'Choose file' }).click()
  await expect(page.getByText('Asha Rao resume.pdf')).toBeVisible()
  await expect(page.locator('.ogs-readas select')).toHaveValue('resume')
  await expect(page.getByRole('checkbox', { name: /CI\/CD Pipelines/ })).toBeChecked()
  await page.locator('.ogs-chip--add', { hasText: 'Vue.js' }).click()
  await noSidewaysScroll(page, 360)
  await page.getByRole('button', { name: /^Continue with 4 skills$/ }).click()
  await expectLanding(page, '/home')
  const claim = await onlyClaim(page)
  expect(claim.docType).toBe('resume')
  expect(claim.contentHash).toBe('fixture-hash')
  expect((claim.skillIds as string[]).sort()).toEqual(['skill_ci_cd', 'skill_javascript', 'skill_sql', 'skill_vue'])
})

test('skills picked by hand are claimed as self-declared', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 860 })
  await page.goto('/tests/desktop-ui/?screen=onboarding')
  await toGoals(page)
  await page.getByRole('button', { name: 'Or pick skills yourself' }).click()
  await expect(page.getByText('Skills many others build on')).toBeVisible()
  await page.locator('.ogs-chip', { hasText: 'Python' }).click()
  await page.locator('.ogs-chip', { hasText: 'Logic' }).click()
  await page.getByRole('button', { name: 'Continue with 2 skills' }).click()
  await expectLanding(page, '/home')
  const claim = await onlyClaim(page)
  expect(claim.docType).toBe('self_declared')
  expect((claim.skillIds as string[]).sort()).toEqual(['skill_logic', 'skill_python'])
})

for (const size of sizes) {
  test(`an under-13 learner gets school goals, tap-to-pick skills and the minor notice (${size.name})`, async ({ page }) => {
    await page.setViewportSize(size)
    await page.goto('/tests/desktop-ui/?screen=onboarding&theme=dark')
    const born = String(new Date().getFullYear() - 10)
    await page.getByRole('button', { name: 'Get started', exact: true }).click()
    await fillYou(page, { year: born })
    // Said when the birthdate is given, before anything is made.
    await expect(page.getByText("Because you're under 18, a parent or guardian must activate your wallet before you can start learning.")).toBeVisible()
    await expect(page.getByText("Your birthdate stays on this device — it's never shared.")).toBeVisible()
    await page.getByRole('button', { name: 'Back', exact: true }).click()
    await toGoals(page, { year: born })
    expect(await callsTo(page, 'create_profile')).toEqual([expect.objectContaining({ roles: ['learner'], birthdate: `${born}-03-08` })])
    await expect(page.getByRole('heading', { name: 'What do you want to learn, and what are you good at already?' })).toBeVisible()
    const filters = page.getByRole('group', { name: 'Goal type' })
    await expect(filters.getByRole('button', { name: 'School' })).toBeVisible()
    await expect(filters.getByRole('button', { name: 'Jobs' })).toHaveCount(0)
    await expect(page.getByText('Tap what you can already do')).toBeVisible()
    await expect(page.getByRole('button', { name: 'Add a report card or certificate instead' })).toBeVisible()
    await expect(page.getByRole('button', { name: /job description/ })).toHaveCount(0)
    await noSidewaysScroll(page, size.width)
    await page.getByRole('button', { name: 'Skip for now' }).click()
    await expectLanding(page, '/guardian-gate')
  })
}

test('somebody who teaches and guides a child links the child inside setup', async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 800 })
  await page.goto('/tests/desktop-ui/?screen=onboarding&theme=dark')
  await toGoals(page, { extras: ['Teach', 'Guide a child'] })
  expect(await callsTo(page, 'create_profile')).toEqual([expect.objectContaining({ roles: ['learner', 'instructor', 'parent'] })])
  await expect(page.locator('.onb-progress')).toHaveText('Step 5 of 6')
  await page.getByRole('button', { name: 'Skip for now' }).click()
  await expect(page.getByRole('heading', { name: 'Link your child' })).toBeVisible()
  await expect(page.getByText("Your child's activation screen shows an invite code.")).toBeVisible()
  await expect(page.getByText('Both devices need to be online to complete the link.')).toBeVisible()
  await noSidewaysScroll(page, 360)
  await expect(page.getByRole('button', { name: 'Link child', exact: true })).toBeDisabled()
  await page.getByRole('button', { name: 'Skip for now' }).click()
  await expectLanding(page, '/guardian')
})

const PHRASE = Array.from({ length: 12 }, () => 'orbit').join(' ')

for (const size of sizes) {
  test(`a wallet is restored from its words, past the look in one tap (${size.name})`, async ({ page }) => {
    await page.setViewportSize(size)
    await page.goto('/tests/desktop-ui/?screen=onboarding&theme=light')
    await page.getByRole('button', { name: 'I have a recovery phrase', exact: true }).click()
    await fillYou(page)
    await next(page)
    await page.getByRole('button', { name: 'Skip for now' }).click()
    await expect(page.getByRole('heading', { name: 'Restore a wallet' })).toBeVisible()
    await expect(page.getByText("There's no automatic cloud backup.")).toBeVisible()
    const phrase = page.getByRole('textbox', { name: 'Recovery phrase' })
    const restore = page.getByRole('button', { name: 'Restore wallet', exact: true })
    await fillPasswords(page)
    await phrase.fill('orbit canyon velvet')
    await expect(phrase).toHaveAccessibleDescription('3 words entered · Recovery phrases must contain 12, 15, or 24 words.')
    await restore.click()
    await expect(phrase).toBeFocused()
    await expect(phrase).toHaveAccessibleDescription(/phrase length is not supported/)
    expect(await callsTo(page, 'restore_profile_with_mnemonic')).toEqual([])
    await phrase.fill(PHRASE)
    await noSidewaysScroll(page, size.width)
    await restore.click()
    await expect(page.locator('.ogs')).toBeVisible()
    expect(await callsTo(page, 'restore_profile_with_mnemonic')).toEqual([expect.objectContaining({ username: 'asha_rao', displayName: 'Asha Rao', mnemonic: PHRASE, roles: ['learner'], birthdate: '1994-03-08' })])
    expect(await callsTo(page, 'create_profile')).toEqual([])
    // Restoring shows no new words, so there are four steps.
    await expect(page.locator('.onb-progress')).toHaveText('Step 4 of 4')
    await page.getByRole('button', { name: 'Skip for now' }).click()
    await expectLanding(page, '/home')
  })
}

test('the username is typed by hand, checked, and a taken one stops setup', async ({ page }) => {
  await page.goto('/tests/desktop-ui/?screen=onboarding')
  await page.getByRole('button', { name: 'Get started', exact: true }).click()
  const username = page.getByRole('textbox', { name: 'Username' })
  await page.getByRole('textbox', { name: 'Your name' }).fill('Asha Rao')
  // Longer than the lookup's delay: a name alone looks nothing up.
  await page.waitForTimeout(700)
  await expect(username).toHaveValue('')
  expect(await callsTo(page, 'check_username_availability')).toEqual([])
  await expect(username).toHaveAccessibleDescription(/^Public\. This is how people find you\./)

  await fillYou(page, { username: 'taken_name' })
  await expect(username).toHaveAccessibleDescription(/already taken/)
  await next(page)
  await expect(page.getByRole('heading', { name: 'About you' })).toBeVisible()
  await expect(username).toBeFocused()

  await username.fill('offline_name')
  await expect(username).toHaveAccessibleDescription(/Can't check availability right now/)
  await username.fill('asha_rao')
  await expect(username).toHaveAccessibleDescription(/@asha_rao is available/)
  expect((await callsTo(page, 'check_username_availability')).map((args) => args.username)).toEqual(['taken_name', 'offline_name', 'asha_rao'])
  await next(page)
  await expect(page.getByRole('heading', { name: 'Make it yours' })).toBeVisible()
})

test('a username found taken after its step was left still stops setup', async ({ page }) => {
  await page.goto('/tests/desktop-ui/?screen=onboarding')
  await page.getByRole('button', { name: 'Get started', exact: true }).click()
  await fillYou(page, { username: 'taken_name' })
  await next(page)
  await next(page)
  await fillPasswords(page)
  await expect.poll(async () => (await callsTo(page, 'check_username_availability')).length).toBe(1)
  await page.getByRole('button', { name: 'Create wallet', exact: true }).click()
  await expect(page.getByRole('textbox', { name: 'Username' })).toBeFocused()
  await expect(page.getByRole('textbox', { name: 'Username' })).toHaveAccessibleDescription(/already taken/)
  expect(await callsTo(page, 'create_profile')).toEqual([])
})

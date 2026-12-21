import { expect, test, type Page } from '@playwright/test'

// The sign-in screens: the Alexandria lockup, round wallet tiles, the
// "Peers arriving" sky (one star per connected peer), the motto at the foot of
// the window, and the seven-step wizard with its merged goals step.

const sizes = [
  { name: 'phone', width: 360, height: 800 },
  { name: 'desktop', width: 1280, height: 860 },
] as const

async function noSidewaysScroll(page: Page, width: number) {
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width)
}

/** Walks the wizard from the welcome screen to the goals step. */
async function toGoals(page: Page, { year = '1994', parent = false } = {}) {
  await page.getByRole('button', { name: 'Create a wallet', exact: true }).click()
  if (parent) await page.getByRole('checkbox', { name: /Parent/ }).click()
  await page.getByRole('button', { name: 'Continue', exact: true }).click()
  await page.getByRole('textbox', { name: 'Day', exact: true }).fill('08')
  await page.getByRole('textbox', { name: 'Month', exact: true }).fill('03')
  await page.getByRole('textbox', { name: 'Year', exact: true }).fill(year)
  await page.getByRole('button', { name: 'Continue', exact: true }).click()
  const texts = page.locator('.onb-content input[type="text"]')
  await texts.nth(0).fill('asha_rao')
  await texts.nth(1).fill('Asha Rao')
  const passwords = page.locator('.onb-content input[type="password"]')
  await passwords.nth(0).fill('correct horse battery')
  await passwords.nth(1).fill('correct horse battery')
  await page.getByRole('button', { name: 'Create wallet', exact: true }).click()
  await page.getByRole('button', { name: "I've written it down" }).click()
  await expect(page.locator('.ogs')).toBeVisible()
}

/** The one `bootstrap_confirm` call the step made. */
async function onlyClaim(page: Page) {
  const claims = await page.evaluate(() => (window as unknown as { onboardingFixture: { calls: { args: Record<string, unknown> }[] } }).onboardingFixture.calls.map((call) => call.args))
  expect(claims).toHaveLength(1)
  return claims[0]!
}

for (const size of sizes) {
  for (const theme of ['light', 'dark'] as const) {
    test(`welcome shows the lockup, wallet wording, the sky and the motto (${size.name}, ${theme})`, async ({ page }) => {
      await page.setViewportSize(size)
      await page.goto(`/tests/desktop-ui/?screen=onboarding&theme=${theme}&peers=6`)
      await expect(page.getByRole('heading', { level: 1, name: 'Alexandria' })).toBeVisible()
      await expect(page.getByRole('button', { name: 'Create a wallet', exact: true })).toBeInViewport()
      await expect(page.getByRole('button', { name: 'Restore a wallet', exact: true })).toBeInViewport()
      await expect(page.locator('.sf-sky')).toHaveAttribute('data-peers', '6')
      await expect(page.locator('.sf-peer:not(.sf-peer--waiting)')).toHaveCount(6)
      const motto = page.getByText('I am, because we all are')
      await expect(motto).toBeInViewport()
      const box = await motto.boundingBox()
      expect(box!.y + box!.height).toBeGreaterThan(size.height - 48)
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

test('the wizard has seven steps and the goals step saves a suggested goal', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 860 })
  await page.goto('/tests/desktop-ui/?screen=onboarding&theme=dark')
  await toGoals(page)
  await expect(page.locator('.onb-rail .onb-step')).toHaveCount(7)
  await expect(page.locator('.onb-kick')).toHaveText('Step 6 of 7')
  await expect(page.getByRole('heading', { name: 'Where are you headed, and what do you already know?' })).toBeVisible()
  await expect(page.getByText('I am, because we all are')).toBeVisible()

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
  await expect(page.getByRole('heading', { name: "You're ready" })).toBeVisible()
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
  await expect(page.getByRole('heading', { name: "You're ready" })).toBeVisible()
  const claim = await onlyClaim(page)
  expect(claim.docType).toBe('self_declared')
  expect((claim.skillIds as string[]).sort()).toEqual(['skill_logic', 'skill_python'])
})

for (const size of sizes) {
  test(`an under-13 learner gets school goals, tap-to-pick skills and the minor notice (${size.name})`, async ({ page }) => {
    await page.setViewportSize(size)
    await page.goto('/tests/desktop-ui/?screen=onboarding&theme=dark')
    await toGoals(page, { year: String(new Date().getFullYear() - 10) })
    await expect(page.getByRole('heading', { name: 'What do you want to learn, and what are you good at already?' })).toBeVisible()
    const filters = page.getByRole('group', { name: 'Goal type' })
    await expect(filters.getByRole('button', { name: 'School' })).toBeVisible()
    await expect(filters.getByRole('button', { name: 'Jobs' })).toHaveCount(0)
    await expect(page.getByText('Tap what you can already do')).toBeVisible()
    await expect(page.getByRole('button', { name: 'Add a report card or certificate instead' })).toBeVisible()
    await expect(page.getByRole('button', { name: /job description/ })).toHaveCount(0)
    await noSidewaysScroll(page, size.width)
    await page.getByRole('button', { name: 'Skip for now' }).click()
    await expect(page.getByText('One more step: your wallet needs a parent or guardian.')).toBeVisible()
  })
}

test('a parent reaches the link-child step with its own subtitle', async ({ page }) => {
  await page.setViewportSize({ width: 360, height: 800 })
  await page.goto('/tests/desktop-ui/?screen=onboarding&theme=dark')
  await toGoals(page, { parent: true })
  await page.getByRole('button', { name: 'Skip for now' }).click()
  await expect(page.getByRole('heading', { name: 'Link your child' })).toBeVisible()
  await expect(page.getByText("Your child's activation screen shows an invite code.")).toBeVisible()
  await expect(page.getByText('Both devices need to be online to complete the link.')).toBeVisible()
  await noSidewaysScroll(page, 360)
})

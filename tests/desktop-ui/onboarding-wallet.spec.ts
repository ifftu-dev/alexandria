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
  await chooseWorkspaces(page, options.extras)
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

/** Adds what was asked for beyond Learn, or skips. */
async function chooseWorkspaces(page: Page, extras: string[] = []) {
  await expect(page.getByRole('heading', { name: 'What else will you do here?' })).toBeVisible()
  for (const extra of extras) await page.getByRole('checkbox', { name: extra }).click()
  if (extras.length) await next(page)
  else await page.getByRole('button', { name: 'Skip', exact: true }).click()
}

async function fillYou(page: Page, { year = '1994', username = 'asha_rao' }: { year?: string, username?: string } = {}) {
  await page.getByRole('textbox', { name: 'Your name' }).fill('Asha Rao')
  await page.getByRole('textbox', { name: 'Day', exact: true }).fill('08')
  await page.getByRole('textbox', { name: 'Month', exact: true }).fill('03')
  await page.getByRole('textbox', { name: 'Year', exact: true }).fill(year)
  await page.getByRole('textbox', { name: 'Username' }).fill(username)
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
      await expect(page.getByRole('heading', { level: 1, name: 'Learn anything. Keep the proof.' })).toBeInViewport()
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
      await expect(tiles.nth(2)).toContainText('Child')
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

// iPhone 17's insets. On a phone the lighthouse stands on the water above the
// title, wherever the buttons, the language and the text size put the title.
const WELCOMES = [
  { name: 'new wallet', width: 402, height: 874, fits: true },
  { name: 'wallet on this device', width: 402, height: 874, existing: true, fits: true },
  { name: 'wallet on this device', width: 402, height: 874, existing: true, theme: 'dark', fits: true },
  { name: 'wallet on this device', width: 360, height: 800, existing: true, fits: true },
  { name: 'new wallet', width: 402, height: 874, locale: 'fr', fits: true },
  { name: 'wallet on this device', width: 402, height: 874, existing: true, locale: 'fr', fits: true },
  { name: 'wallet on this device', width: 360, height: 800, existing: true, locale: 'ur', fits: true },
  { name: 'wallet on this device', width: 360, height: 640, existing: true, locale: 'fr', fits: false },
  { name: 'wallet on this device, large text', width: 402, height: 874, existing: true, text: '160%', fits: false },
]
for (const { name, width, height, fits, existing = false, theme = 'light', locale = 'en', text } of WELCOMES) {
  test(`welcome keeps the lighthouse above the title (${name}, ${locale}, ${theme}, ${width}x${height})`, async ({ page }, info) => {
    await page.setViewportSize({ width, height })
    await page.goto(`/tests/desktop-ui/?screen=onboarding&theme=${theme}&locale=${locale}${existing ? '&existing=many' : ''}`)
    await expect(page.locator('.onb-welcome__go button')).toHaveCount(existing ? 3 : 2)
    await page.evaluate((size) => {
      const root = document.documentElement.style
      root.setProperty('--sat', '62px')
      root.setProperty('--sab', '34px')
      if (size) root.fontSize = size
    }, text)
    const layout = () => page.evaluate(() => {
      const rect = (selector: string) => document.querySelector(selector)!.getBoundingClientRect()
      const scroller = document.querySelector('.ob')!.parentElement!
      const back = rect('.ob-back')
      const water = parseFloat(getComputedStyle(document.querySelector('.scene')!, '::after').height)
      return {
        overflow: scroller.scrollHeight - scroller.clientHeight,
        sideways: scroller.scrollWidth - scroller.clientWidth,
        scrolled: scroller.scrollTop,
        back: { top: back.top, bottom: back.bottom },
        brandTop: rect('.onb-top').top,
        lastAction: Math.max(...[...document.querySelectorAll('.onb-welcome__go button')].map((button) => button.getBoundingClientRect().bottom)),
        towerRoom: rect('.scene__tower').top - rect('.onb-top').bottom,
        tower: rect('.scene__tower').height,
        titleOverTower: rect('.onb-title').top - rect('.scene__door').bottom,
        titleOverWater: rect('.onb-title').top - (back.bottom - water),
      }
    })
    const aligned = async () => {
      await expect.poll(async () => (await layout()).titleOverWater).toBeGreaterThanOrEqual(7.5)
      const at = await layout()
      expect(at.titleOverWater).toBeLessThanOrEqual(13)
      expect(at.titleOverTower).toBeGreaterThanOrEqual(8)
      expect(at.tower).toBeGreaterThan(fits ? 150 : 80)
      expect(at.towerRoom).toBeGreaterThanOrEqual(0)
      expect(at.sideways).toBeLessThanOrEqual(0)
      return at
    }
    await expect.poll(async () => (await layout()).brandTop).toBeGreaterThanOrEqual(62)
    const at = await aligned()
    await page.screenshot({ path: info.outputPath('welcome.png') })
    expect(at.back.top).toBeLessThanOrEqual(0)
    expect(at.back.bottom).toBeGreaterThanOrEqual(height)
    if (fits) {
      expect(at.overflow).toBeLessThanOrEqual(0)
      expect(at.lastAction).toBeLessThanOrEqual(height - 34)
    } else {
      // Too much for the screen: it scrolls, and the scene goes with the words.
      expect(at.overflow).toBeGreaterThan(0)
      await page.locator('[data-picker]').scrollIntoViewIfNeeded()
      await page.evaluate(() => { const el = document.querySelector('.ob')!.parentElement!; el.scrollTop = el.scrollHeight })
      const end = await aligned()
      expect(end.scrolled).toBeGreaterThan(0)
      expect(end.lastAction).toBeLessThanOrEqual(height - 34)
      // scrollHeight is an integer, while the translated content can end on a half pixel.
      expect(Math.round(end.back.bottom)).toBeGreaterThanOrEqual(height)
    }
  })
}

const ACCENTS = ['indigo', 'emerald', 'amber', 'rose', 'sky', 'violet', 'lime', 'magenta', 'electric', 'orange', 'black']

/**
 * The lowest contrast of each welcome label against what is painted behind it:
 * the labels are hidden, and every pixel of their boxes is read back.
 */
async function labelContrasts(page: Page) {
  const labels = await page.evaluate(() => ['.onb-brand span', '.locale-dd__current', '.locale-dd__compact', '.onb-daynight', '.onb-title', '.onb-lead', '[data-next]', '[data-restore]', '[data-picker]', '.sky-motto'].flatMap((selector) => {
    const el = document.querySelector<HTMLElement>(selector)
    if (!el || !el.checkVisibility()) return []
    const range = document.createRange()
    range.selectNodeContents(el)
    return [{ selector, color: getComputedStyle(el).color, boxes: [...range.getClientRects()].map(({ x, y, width, height }) => ({ x, y, width, height })) }]
  }))
  const hide = await page.addStyleTag({ content: `.ob-main, .ob-main *, .sky-motto { color: transparent !important; transition: none !important; }
    .ob-main svg, .scene__stars { visibility: hidden !important; }` })
  const shot = (await page.screenshot({ scale: 'css' })).toString('base64')
  await hide.evaluate((el) => (el as unknown as Element).remove())
  return page.evaluate(async ({ shot, labels }) => {
    const image = new Image()
    image.src = `data:image/png;base64,${shot}`
    await image.decode()
    const canvas = document.createElement('canvas')
    canvas.width = image.width
    canvas.height = image.height
    const context = canvas.getContext('2d', { willReadFrequently: true })!
    const luminance = (rgb: ArrayLike<number>) => [0.2126, 0.7152, 0.0722].reduce((sum, weight, i) => {
      const channel = rgb[i]! / 255
      return sum + weight * (channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4)
    }, 0)
    return labels.map(({ selector, color, boxes }) => {
      // The canvas turns any CSS colour into the sRGB it paints.
      context.fillStyle = color
      context.fillRect(0, 0, 1, 1)
      const ink = luminance(context.getImageData(0, 0, 1, 1).data)
      context.drawImage(image, 0, 0)
      let worst = 21
      for (const box of boxes) {
        const { data } = context.getImageData(Math.round(box.x), Math.round(box.y), Math.max(1, Math.round(box.width)), Math.max(1, Math.round(box.height)))
        for (let i = 0; i < data.length; i += 4) {
          const ground = luminance(data.subarray(i, i + 3))
          worst = Math.min(worst, (Math.max(ink, ground) + 0.05) / (Math.min(ink, ground) + 0.05))
        }
      }
      return { selector, contrast: Math.round(worst * 100) / 100 }
    })
  }, { shot, labels })
}

for (const size of [{ name: 'phone', width: 402, height: 874 }, { name: 'small desktop', width: 900, height: 700 }, { name: 'desktop', width: 1280, height: 860 }]) {
  for (const theme of ['light', 'dark'] as const) {
    test(`welcome words read on the scene in every highlight (${size.name}, ${theme})`, async ({ page }) => {
      await page.setViewportSize(size)
      await page.emulateMedia({ reducedMotion: 'reduce' })
      await page.goto(`/tests/desktop-ui/?screen=onboarding&theme=${theme}&existing=many`)
      await expect(page.locator('[data-picker]')).toBeVisible()
      await page.addStyleTag({ content: '*, *::before, *::after { transition: none !important; animation: none !important; }' })
      for (const accent of ACCENTS) {
        await page.evaluate((name) => { document.documentElement.dataset.accent = name }, accent)
        const contrasts = await labelContrasts(page)
        expect(contrasts).toHaveLength(size.name === 'phone' ? 8 : 9)
        // The title is large text (WCAG AA 3:1); the beam crosses it on a wide window.
        for (const { selector, contrast } of contrasts) expect.soft(contrast, `${accent} ${selector}`).toBeGreaterThanOrEqual(selector === '.onb-title' ? 3 : 4.5)
      }
    })
  }
}

for (const size of [{ name: 'desktop', width: 1280, height: 860 }, { name: 'phone', width: 360, height: 800 }]) {
  test(`a crowded wallet picker finds and moves by keyboard (${size.name})`, async ({ page }) => {
    await page.setViewportSize(size)
    await page.goto('/tests/desktop-ui/?screen=profiles&existing=crowd')
    const tiles = page.locator('.wallet-tile')
    await expect(tiles).toHaveCount(12)
    await noSidewaysScroll(page, size.width)
    await expect(tiles.first()).toContainText('Ash')

    // Down lands on the tile directly below, and Up returns.
    await page.keyboard.press('ArrowRight')
    await expect(tiles.first()).toBeFocused()
    const first = await tiles.first().boundingBox()
    await page.keyboard.press('ArrowDown')
    const below = await page.locator('.wallet-tile:focus').boundingBox()
    expect(below!.y).toBeGreaterThan(first!.y + first!.height - 1)
    expect(Math.abs(below!.x - first!.x)).toBeLessThan(2)
    await page.keyboard.press('ArrowUp')
    await expect(tiles.first()).toBeFocused()

    await page.keyboard.press('/')
    const find = page.getByRole('searchbox', { name: 'Find by name or wallet number' })
    await expect(find).toBeFocused()
    await find.fill('juniper')
    await expect(tiles).toHaveCount(2)
    await find.fill('zoe')
    await expect(tiles).toHaveCount(1)
    await find.press('Enter')
    await expect(page.getByRole('heading', { name: 'Zoë' })).toBeVisible()
    await expect(page.locator('input[type="password"]')).toBeFocused()
    await page.keyboard.press('Escape')
    await expect(tiles.first()).toBeFocused()
  })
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

test('setup has six steps and the goals step saves a suggested goal', async ({ page }) => {
  await page.setViewportSize({ width: 1280, height: 860 })
  await page.goto('/tests/desktop-ui/?screen=onboarding&theme=dark')
  await toGoals(page)
  await expect(page.locator('.onb-progress i')).toHaveCount(6)
  await expect(page.locator('.onb-progress')).toHaveText('Step 6 of 6')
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
  await toGoals(page, { extras: ['Teach', 'Family'] })
  expect(await callsTo(page, 'create_profile')).toEqual([expect.objectContaining({ roles: ['learner', 'instructor', 'parent'] })])
  await expect(page.locator('.onb-progress')).toHaveText('Step 6 of 7')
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
    await chooseWorkspaces(page)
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
    // Restoring shows no new words, so there are five steps.
    await expect(page.locator('.onb-progress')).toHaveText('Step 5 of 5')
    await page.getByRole('button', { name: 'Skip for now' }).click()
    await expectLanding(page, '/home')
  })
}

test('a username is suggested from the first name, stays editable, and a taken one stops setup', async ({ page }) => {
  await page.goto('/tests/desktop-ui/?screen=onboarding')
  await page.getByRole('button', { name: 'Get started', exact: true }).click()
  const username = page.getByRole('textbox', { name: 'Username' })
  const name = page.getByRole('textbox', { name: 'Your name' })
  await name.pressSequentially('Zoë Rao')
  await expect(username).toHaveValue(/^zoe\d{4}$/)
  // Longer than the lookup's delay: an unfinished name looks nothing up.
  await page.waitForTimeout(700)
  expect(await callsTo(page, 'check_username_availability')).toEqual([])
  await expect(username).toHaveAccessibleDescription(/^Public\. This is how people find you\./)
  await name.press('Tab')
  await expect(username).toHaveAccessibleDescription(/@zoe\d{4} is available/)
  const suggested = await username.inputValue()

  await fillYou(page, { username: 'taken_name' })
  await expect(username).toHaveAccessibleDescription(/already taken/)
  await next(page)
  await expect(page.getByRole('heading', { name: 'About you' })).toBeVisible()
  await expect(username).toBeFocused()

  await username.fill('offline_name')
  await expect(username).toHaveAccessibleDescription(/Can't check availability right now/)
  await username.fill('asha_rao')
  await expect(username).toHaveAccessibleDescription(/@asha_rao is available/)
  expect((await callsTo(page, 'check_username_availability')).map((args) => args.username)).toEqual([suggested, expect.stringMatching(/^asha\d{4}$/), 'taken_name', 'offline_name', 'asha_rao'])
  await name.fill('Someone Else')
  await expect(username).toHaveValue('asha_rao')
  await next(page)
  await chooseWorkspaces(page)
  await expect(page.getByRole('heading', { name: 'Make it yours' })).toBeVisible()
})

test('a username found taken after its step was left still stops setup', async ({ page }) => {
  await page.goto('/tests/desktop-ui/?screen=onboarding')
  await page.getByRole('button', { name: 'Get started', exact: true }).click()
  await fillYou(page, { username: 'taken_name' })
  await next(page)
  await chooseWorkspaces(page)
  await next(page)
  await fillPasswords(page)
  await expect.poll(async () => (await callsTo(page, 'check_username_availability')).map((args) => args.username)).toContain('taken_name')
  await page.getByRole('button', { name: 'Create wallet', exact: true }).click()
  await expect(page.getByRole('textbox', { name: 'Username' })).toBeFocused()
  await expect(page.getByRole('textbox', { name: 'Username' })).toHaveAccessibleDescription(/already taken/)
  expect(await callsTo(page, 'create_profile')).toEqual([])
})

for (const size of sizes) {
  test(`locking shows an inert alphabetic picker until cleanup succeeds (${size.name})`, async ({ page }) => {
    await page.setViewportSize(size)
    await page.goto('/tests/desktop-ui/?screen=lock&existing=crowd&peers=4')
    await expect(page.getByRole('status')).toHaveText('Locking…')
    const grid = page.locator('[data-picker-grid]')
    await expect(grid).toBeVisible()
    await expect(grid).toHaveAttribute('inert', '')
    await expect(grid.locator('.wallet-tile__name').first()).toHaveText('Ash')
    await expect(grid.locator('button:disabled')).toHaveCount(13)
    await expect(grid.locator('button:enabled')).toHaveCount(0)
    await page.keyboard.press('/')
    await page.keyboard.press('ArrowRight')
    await page.keyboard.press('Enter')
    await expect(page.locator('input, [data-picker-grid] :focus')).toHaveCount(0)
    await expect(page.getByRole('status')).toHaveText('Locking…')
    await noSidewaysScroll(page, size.width)

    await page.goto('/tests/desktop-ui/?screen=lock&existing=crowd&lock=failed')
    await expect(grid).toHaveCount(0)
    await expect(page.getByRole('button', { name: 'Retry' })).toBeVisible()
    await expect(page.locator('button')).toHaveCount(1)
  })
}

import { expect, test, type Page } from '@playwright/test'
import type { GuardianActivation, GuardianActivationStep } from '../../src/types'
import { navigateShell, openShell } from './appShellHelpers'
import { childEntry, openGuardianGate } from './guardian-gate-fixture'

// Every activation tracker state on both devices, at phone and desktop
// widths, light and dark. Set ACTIVATION_SHOTS to a folder to save a
// screenshot of each.

const shots = process.env.ACTIVATION_SHOTS
const STEPS: GuardianActivationStep[] = ['code', 'reaching', 'confirm', 'finishing', 'linked', 'away']
const PICTURES = ['fox', 'kite', 'pear']

function details(step: GuardianActivationStep): Partial<GuardianActivation> {
  const now = Date.now()
  return {
    step,
    other_name: step === 'code' ? null : 'Sam',
    presence: step === 'away' ? 'seen' : step === 'code' ? 'never' : 'open',
    other_seen_at: step === 'code' ? null : new Date(now - (step === 'away' ? 180_000 : 2_000)).toISOString(),
    pictures: step === 'reaching' || step === 'code' ? [] : PICTURES,
  }
}

const childHeading: Record<GuardianActivationStep, string | RegExp> = {
  code: 'Give this code to your guardian',
  reaching: 'Sam entered your code',
  confirm: 'Is Sam your guardian?',
  finishing: 'Linking you with Sam…',
  linked: "You're linked with Sam",
  away: "Sam's device closed before we finished",
}
const adultHeading: Record<GuardianActivationStep, string> = {
  code: "Enter your child's code",
  reaching: "Looking for Asha's device…",
  confirm: 'Ask Asha to tap Yes',
  finishing: 'Linking you with Asha…',
  linked: 'Asha is linked',
  away: "Asha's device closed before we finished",
}

async function save(page: Page, name: string) {
  if (!shots) return
  await page.screenshot({ path: `${shots}/${name}.png`, animations: 'disabled' })
}

async function noSidewaysScroll(page: Page) {
  expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(1)
}

for (const width of [360, 1280]) {
  const device = width === 360 ? 'phone' : 'desktop'
  for (const theme of ['light', 'dark'] as const) {
    test(`learner tracker states at ${width}px in ${theme}`, async ({ page }) => {
      for (const step of STEPS) {
        const entry = childEntry({ ...details(step), offer_id: step === 'code' ? null : 'sam-offer', code: step === 'code' ? 'alexandria-guardian:eyJ2IjoxfQ' : null, answered: step === 'finishing' })
        await openGuardianGate(page, { theme, width, entries: [entry] })
        await expect(page.getByRole('heading', { name: childHeading[step] })).toBeVisible()
        await expect(page.getByText('did:')).toHaveCount(0)
        if (step === 'confirm') {
          await expect(page.getByTestId('activation-pictures')).toHaveText(/Fox.*Kite.*Pear/)
          // Yes and No sit above the fold; the full disclosure opens on tap.
          await expect(page.getByRole('button', { name: 'Yes, Sam is my guardian' })).toBeInViewport({ ratio: 1 })
          await expect(page.getByRole('button', { name: "No, that's not them" })).toBeInViewport({ ratio: 1 })
          await expect(page.getByText('Saying yes shares your name and learning updates with Sam.')).toBeVisible()
          const consent = page.getByTestId('activation-consent')
          const fullText = consent.getByText(/this adult receives your name, date of birth/)
          await expect(fullText).toBeHidden()
          await save(page, `child-${step}-${device}-${theme}`)
          await consent.getByText('What Sam will see').click()
          await expect(fullText).toBeVisible()
          await save(page, `child-${step}-open-${device}-${theme}`)
          await noSidewaysScroll(page)
          continue
        }
        if (step === 'away') {
          await expect(page.getByText(/Seen 3 min(utes)? ago/)).toBeVisible()
          await expect(page.getByRole('button', { name: "I'll finish later" })).toBeVisible()
        }
        if (step === 'linked') await expect(page.getByRole('button', { name: 'Continue' })).toBeVisible()
        await noSidewaysScroll(page)
        await save(page, `child-${step}-${device}-${theme}`)
      }
    })

    test(`guardian tracker states at ${width}px in ${theme}`, async ({ page }) => {
      for (const step of STEPS) {
        await openShell(page, '/home', { viewport: { width, height: width === 360 ? 860 : 900 }, theme, guardian: true })
        const entry: GuardianActivation | null = step === 'code' ? null : {
          ...childEntry(details(step)), ...(step === 'reaching' ? { presence: 'never' as const, other_seen_at: null } : {}), id: 'link-asha', side: 'guardian', other_name: 'Asha', code: null, expires_at: null,
          next_retry_at: step === 'reaching' || step === 'away' ? new Date(Date.now() + 4_000).toISOString() : null,
        }
        await page.evaluate((entries) => {
          const api = (window as unknown as { __TAURI_INTERNALS__: { invoke: (cmd: string, args?: unknown) => Promise<unknown> } }).__TAURI_INTERNALS__
          const invoke = api.invoke
          api.invoke = async (cmd, args) => cmd === 'guardian_activation_list' ? entries
            : cmd === 'guardian_list_links' ? [] : invoke(cmd, args)
        }, entry ? [entry] : [])
        await navigateShell(page, '/guardian')
        const tracker = page.getByTestId('guardian-activations')
        if (step === 'code') await page.getByRole('button', { name: 'Link child', exact: true }).click()
        await expect(tracker.getByRole('heading', { name: adultHeading[step] })).toBeVisible()
        if (step === 'code') {
          await tracker.getByRole('textbox', { name: 'Code' }).fill('not a code')
          await tracker.getByRole('button', { name: /^Link / }).click()
          await expect(tracker.getByText("That doesn't look like a guardian code.", { exact: false })).toBeVisible()
          await tracker.getByRole('textbox', { name: 'Code' }).fill('')
          await expect(tracker.getByText("That doesn't look like a guardian code.", { exact: false })).toHaveCount(0)
          await expect(tracker.getByText('It\'s on your child\'s screen under “Give this code to your guardian”.')).toBeVisible()
        }
        if (step === 'reaching') {
          await expect(tracker.getByText(/Next try in \d s\./)).toBeVisible()
          await expect(tracker.getByRole('button', { name: 'Try now' })).toBeVisible()
        }
        if (step === 'confirm') await expect(tracker.getByTestId('activation-pictures')).toHaveText(/Fox.*Kite.*Pear/)
        if (step === 'linked') await expect(tracker.getByRole('button', { name: "Open Asha's notebook" })).toBeVisible()
        if (step === 'away') await expect(tracker.getByRole('button', { name: 'Try now' })).toBeVisible()
        await expect(tracker.getByTestId('activation-me').first()).toHaveText('Motion learner')
        if (step !== 'code') {
          // Both notebook actions show in full, wrapping rather than clipping.
          for (const action of [page.getByRole('link', { name: 'Create a local notebook' }), page.getByRole('button', { name: 'Link child', exact: true })]) {
            const box = await action.boundingBox()
            expect(box && box.x >= 0 && box.x + box.width <= width).toBe(true)
            expect(await action.evaluate(el => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(1)
            // Scrolled to, nothing on top of it: the tab bar and Ask button leave it clear.
            expect(await action.evaluate((el) => {
              el.scrollIntoView({ block: 'center' })
              const r = el.getBoundingClientRect()
              const mid = r.top + r.height / 2
              return [[r.left + 6, mid], [r.right - 6, mid], [r.left + r.width / 2, r.top + 4], [r.left + r.width / 2, r.bottom - 4]]
                .every(([x, y]) => el.contains(document.elementFromPoint(x!, y!)))
            })).toBe(true)
          }
        }
        await expect(tracker.getByText('did:')).toHaveCount(0)
        await noSidewaysScroll(page)
        await tracker.scrollIntoViewIfNeeded()
        await save(page, `parent-${step}-${device}-${theme}`)
      }
    })
  }
}

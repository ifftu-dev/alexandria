import { expect, test, type Locator, type Page } from '@playwright/test'
import { navigateShell, openShell } from './appShellHelpers'

// A parent's view of help requests and classrooms on the child page, and the
// Safety contacts page, over `motionBackend` with per-test answers. People are
// named; a DID or a classroom ID is never printed.
const VIEWPORTS = [{ width: 360, height: 780 }, { width: 1280, height: 860 }] as const
const THEMES = ['light', 'dark'] as const
const CHILD = '/guardian/child/link-fixture'
const ORG_LEARNER = 'did:fixture:org-learner-mira'

/** Answer `answers` (by command) before the fixture backend, from now on. */
async function answer(page: Page, answers: Record<string, unknown>) {
  await page.evaluate((answers) => {
    const api = (window as unknown as { __TAURI_INTERNALS__: { invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown> } }).__TAURI_INTERNALS__
    const invoke = api.invoke
    api.invoke = async (cmd, args) => {
      if (cmd === 'guardian_get_child_activity') {
        const tables = answers.guardian_get_child_activity as Record<string, unknown[]> | undefined
        if (tables) return structuredClone(tables[String(args?.table)] ?? [])
      }
      return cmd in answers ? structuredClone(answers[cmd]) : invoke(cmd, args)
    }
  }, answers)
}

async function noSidewaysScroll(page: Page) {
  expect(await page.locator('main').first().evaluate(el => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(1)
  expect(await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)).toBeLessThanOrEqual(1)
}

/** A card the app draws: rounded, bordered, on its own surface. */
async function expectCard(card: Locator) {
  const style = await card.evaluate((el) => {
    const css = getComputedStyle(el)
    return { radius: parseFloat(css.borderTopLeftRadius), border: parseFloat(css.borderTopWidth), background: css.backgroundColor }
  })
  expect(style.radius).toBeGreaterThan(0)
  expect(style.border).toBeGreaterThan(0)
  expect(style.background).not.toBe('rgba(0, 0, 0, 0)')
}

for (const viewport of VIEWPORTS) for (const theme of THEMES) {
  test.describe(`${viewport.width}px ${theme}`, () => {
    test('the child page shows an empty help requests card that names the child', async ({ page }) => {
      await openShell(page, '/home', { guardian: true, theme, viewport })
      await navigateShell(page, CHILD)
      const inbox = page.getByTestId('safety-inbox')
      await expect(inbox.getByRole('heading', { name: 'Help requests' })).toBeVisible()
      await expectCard(inbox)
      await expect(inbox).toContainText('No help requests')
      await expect(inbox).toContainText('If Asha asks for help, it shows up here.')
      await expect(inbox.getByRole('button', { name: 'Check again' })).toBeVisible()
      await expect(inbox.getByRole('switch', { name: 'Receive help requests from this learner' })).toBeVisible()
      await expect(inbox.locator('summary', { hasText: 'Approve this host and room' })).toBeVisible()
      await noSidewaysScroll(page)
    })

    test('help requests list their senders by name and open in place', async ({ page }) => {
      await openShell(page, '/home', { guardian: true, theme, viewport })
      await answer(page, {
        safety_inbox: [
          { sender: 'Asha', route: 'family:link-fixture', id: 'r1', seen: false, received_at: '2026-12-20 08:42:00' },
          { sender: ORG_LEARNER, route: 'org:school.example', id: 'r2', seen: true, received_at: '2026-12-17 18:05:00' },
        ],
        safety_read: 'Can we go through the fractions homework tonight?',
        safety_family_available: true,
        resolve_display_names: { [ORG_LEARNER]: 'Mira Shah' },
      })
      await navigateShell(page, CHILD)
      const inbox = page.getByTestId('safety-inbox')
      await expect(inbox.getByText('1 new')).toBeVisible()
      await expect(inbox.getByRole('switch', { name: 'Receive help requests from this learner' })).toHaveAttribute('aria-checked', 'true')
      const fromAsha = inbox.getByRole('button', { name: 'Open the request from Asha' })
      await expect(inbox.getByRole('button', { name: 'Open the request from Mira Shah' })).toBeVisible()
      await expect(inbox).not.toContainText('did:')
      await fromAsha.click()
      await expect(fromAsha).toHaveAttribute('aria-expanded', 'true')
      await expect(inbox.getByText('Can we go through the fractions homework tonight?')).toBeVisible()
      await noSidewaysScroll(page)
    })

    test('the Classes tab names each class, never its ID', async ({ page }) => {
      await openShell(page, '/home', { guardian: true, theme, viewport })
      const roomId = 'b2a9c4e61f7d0384a5c2e9f1b6d7a830'
      await answer(page, { guardian_get_child_activity: { classroom_members: [
        { classroom_id: roomId, classroom_name: 'Maths club', role: 'member', display_name: 'Asha', joined_at: '2026-11-02T09:00:00Z' },
        { classroom_id: 'c41f9e0b7a2d6358e1f0c9b4a7d2e615', role: 'member', display_name: 'Asha', joined_at: '2026-11-03T09:00:00Z' },
      ] } })
      await navigateShell(page, CHILD)
      await page.getByRole('tab', { name: 'Classes' }).click()
      const panel = page.locator('[data-guardian-panel]')
      await expect(panel.getByText('Maths club', { exact: true })).toBeVisible()
      await expect(panel.getByText('Class', { exact: true })).toBeVisible()
      await expect(panel).not.toContainText(roomId.slice(0, 12))
      await expect(panel).not.toContainText('c41f9e0b')
      await noSidewaysScroll(page)
    })

    test('the Safety contacts page is laid out in cards with labelled fields', async ({ page }) => {
      await openShell(page, '/home', { guardian: true, theme, viewport })
      await answer(page, { safety_settings: { endpoint: { profile: 'fixture-profile', device: 'fixture-device' }, domains: ['school.example'] } })
      await navigateShell(page, '/safety/contacts')
      const root = page.getByTestId('safety-contacts')
      // One page heading: the top bar's on a phone, the page's own on a desktop.
      const heading = page.getByRole('heading', { level: 1, name: 'Safety contacts' })
      await expect(heading).toHaveCount(1)
      await expect((viewport.width < 768 ? page.getByRole('banner') : root).locator(heading)).toBeVisible()
      await expectCard(root.getByTestId('safety-inbox'))
      const independent = root.getByRole('heading', { name: 'Independent contact' })
      await expect(independent).toBeVisible()
      await expectCard(independent.locator('xpath=ancestor::section[1]'))
      await expect(root.getByRole('heading', { name: 'Your profile and device code' })).toBeVisible()
      await expect(root.getByTestId('safety-device-code')).toContainText('fixture-device')
      await expect(root.getByRole('textbox', { name: 'Appointment code from your organisation' })).toBeVisible()
      await expect(root.getByRole('button', { name: 'Verify appointment' })).toBeDisabled()
      await root.getByText('Manage organisation appointments').click()
      await expect(root.getByRole('combobox', { name: 'Organisation' })).toHaveValue('school.example')
      await expect(root.getByRole('textbox', { name: 'Contact’s name' })).toBeVisible()
      await expect(root.getByRole('button', { name: 'Appoint or replace contact' })).toBeVisible()
      await noSidewaysScroll(page)
    })

    test('the Safety contacts page says when no organisation is set up', async ({ page }) => {
      await openShell(page, '/home', { guardian: true, theme, viewport })
      await answer(page, { safety_settings: { endpoint: { profile: 'fixture-profile', device: 'fixture-device' }, domains: [] } })
      await navigateShell(page, '/safety/contacts')
      const root = page.getByTestId('safety-contacts')
      await expect(root.getByText('This network has no independent support organisation configured.')).toBeVisible()
      await expect(root.getByRole('textbox')).toHaveCount(0)
      await noSidewaysScroll(page)
    })
  })
}

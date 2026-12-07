import { expect, test, type Page } from '@playwright/test'
import { callRecord, DESKTOP, openCall, PHONE } from './callFixture'

// Each person gives their own choices on their own device: the host shows
// status only, and a choice arriving over the fake room channel changes the
// row of the participant it names and no other.

interface Choices { transcript: boolean, integrity: boolean, camera: boolean, voice: boolean }
type Fixture = { callFixture: { consent: (nodeId: string, choices: Choices) => void, sentConsent: { subject: unknown, choices: Choices }[] } }

function sendChoices(page: Page, nodeId: string, choices: Choices) {
  return page.evaluate(([node, value]) => (window as unknown as Fixture).callFixture.consent(node, value), [nodeId, choices] as const)
}

function sentConsent(page: Page) {
  return page.evaluate(() => structuredClone((window as unknown as Fixture).callFixture.sentConsent))
}

for (const theme of ['light', 'dark'] as const) {
  test(`a choice arriving for one participant changes only their row (${theme})`, async ({ page }) => {
    await openCall(page, { seat: 'panel', people: 3, choicesPending: true, theme, viewport: DESKTOP })
    const panel = page.getByRole('region', { name: 'Call panels' })
    await panel.getByRole('tab', { name: 'People' }).click()
    const rows = panel.getByTestId('consent-row')
    await expect(rows).toHaveCount(3)
    const jordan = rows.filter({ hasText: 'Jordan Ellis' })
    const amara = rows.filter({ hasText: 'Amara Okafor' })
    await expect(jordan.getByText('Transcript: not answered yet')).toBeVisible()
    await expect(jordan.getByText('Voice checks: not answered yet')).toBeVisible()
    await expect(amara.getByText('Transcript: not answered yet')).toBeVisible()
    // The host has no control that answers for anyone else.
    await expect(jordan.getByRole('button')).toHaveCount(0)
    await expect(amara.getByRole('button')).toHaveCount(0)
    await expect(panel.getByRole('tab', { name: 'Signals' })).toHaveCount(0)

    await sendChoices(page, 'node-2', { transcript: true, integrity: true, camera: false, voice: true })
    await expect(jordan.getByText('Transcript: on')).toBeVisible()
    await expect(jordan.getByText('Camera checks: declined')).toBeVisible()
    await expect(jordan.getByText('Voice checks: on')).toBeVisible()
    await expect(jordan.getByText('chose on their own device')).toBeVisible()
    await expect(amara.getByText('Transcript: not answered yet')).toBeVisible()
    // Voice checks allowed: the panel's Signals tab follows the candidate's own answer.
    await expect(panel.getByRole('tab', { name: 'Signals' })).toBeVisible()

    // Withdrawn on the candidate's device: the row and the capability follow.
    await sendChoices(page, 'node-2', { transcript: false, integrity: false, camera: false, voice: false })
    await expect(jordan.getByText('Voice checks: declined')).toBeVisible()
    await expect(panel.getByRole('tab', { name: 'Signals' })).toHaveCount(0)
    expect((await callRecord(page)).forbidden).toEqual([])
  })
}

for (const [size, viewport] of Object.entries({ phone: PHONE, desktop: DESKTOP })) {
  test(`the candidate's Checks on chip offers change and withdraw (${size})`, async ({ page }) => {
    await openCall(page, { seat: 'candidate', checks: true, viewport })
    const chip = page.getByRole('button', { name: 'Checks on', exact: true })
    await chip.click()
    const dialog = page.getByRole('dialog', { name: 'What is running' })
    await expect(dialog.getByText('Integrity check on')).toBeVisible()
    const transcript = dialog.getByRole('checkbox', { name: /Let the panel keep a transcript/ })
    await expect(transcript).not.toBeChecked()
    await transcript.check()
    await dialog.getByRole('button', { name: 'Save changes' }).click()
    await expect(dialog).toBeHidden()
    expect((await sentConsent(page)).slice(-1)[0]).toEqual({ subject: 'candidate', choices: { transcript: true, integrity: true, camera: false, voice: false } })

    // The same choices from More.
    await page.getByRole('button', { name: 'More', exact: true }).click()
    await page.getByRole('button', { name: 'Your choices', exact: true }).click()
    await expect(dialog.getByRole('checkbox', { name: /Let the panel keep a transcript/ })).toBeChecked()
    const stop = dialog.getByRole('button', { name: 'Stop the checks' })
    // Measured once the dialog has finished entering.
    await expect.poll(async () => (await stop.boundingBox())?.height ?? 0).toBeGreaterThanOrEqual(44)
    await stop.click()
    await expect(dialog).toBeHidden()
    expect((await sentConsent(page)).slice(-1)[0]).toEqual({ subject: 'candidate', choices: { transcript: true, integrity: false, camera: false, voice: false } })
    await expect(chip).toHaveCount(0)
  })
}

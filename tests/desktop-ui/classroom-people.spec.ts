import { expect, test, type Locator, type Page } from '@playwright/test'
import { THEMES, horizontalOverflow, navigateShell, openShell } from './appShellHelpers'

// Every classroom surface names people: display name, else @username, else
// the neutral "Member" label. An address is never a name.

const PHONE = { width: 360, height: 780 }
const DESKTOP = { width: 1280, height: 800 }
const ROOM = '/classrooms/classroom-fixture'
const ADDRESS = /did:|stake[-_]/

/** With CLASSROOM_SHOTS set, keep a screenshot of each surface there. */
async function shot(page: Page, name: string) {
  const dir = process.env.CLASSROOM_SHOTS
  if (dir) await page.screenshot({ path: `${dir}/${name}.png`, fullPage: false })
}

async function expectNamed(region: Locator) {
  for (const name of ['Fixture instructor', 'Tom Lee', '@kim']) await expect(region).toContainText(name)
  await expect(region).toContainText('Member')
  await expect(region).not.toContainText(ADDRESS)
}

for (const theme of THEMES) for (const [size, viewport] of [['desktop', DESKTOP], ['phone', PHONE]] as const) {
  test(`the member list names everyone (${size}, ${theme})`, async ({ page }) => {
    await openShell(page, ROOM, { theme, viewport })
    await expect(page.locator('[data-classroom-message]').first()).toBeVisible()
    let list: Locator
    if (size === 'desktop') {
      list = page.getByTestId('classroom-desktop-members')
    } else {
      await page.getByRole('button', { name: 'Members' }).first().click()
      list = page.getByTestId('classroom-members-drawer')
    }
    await expect(list).toBeVisible()
    await shot(page, `members-${size}-${theme}`)
    await expectNamed(list)
    await expect(page.locator('body')).not.toContainText(ADDRESS)
  })

  test(`settings name the members and let the owner edit the classroom (${size}, ${theme})`, async ({ page }) => {
    await openShell(page, ROOM, { theme, viewport })
    await navigateShell(page, `${ROOM}/settings`)
    const members = page.getByTestId('classroom-settings-members')
    await expect(members).toBeVisible()
    await shot(page, `settings-${size}-${theme}`)
    await members.scrollIntoViewIfNeeded()
    await shot(page, `settings-members-${size}-${theme}`)
    await expectNamed(members)
    await expect(page.getByRole('textbox', { name: 'Name' })).toHaveValue('Algorithms club')
    await expect(page.getByTestId('classroom-invite')).toHaveValue(/^alexandria-classroom:/)
    await expect(page.locator('main')).not.toContainText(ADDRESS)
    expect(await horizontalOverflow(page)).toEqual({ scrollers: [], outside: [] })
  })

  test(`join requests name the requester; the account stays a secondary detail (${size}, ${theme})`, async ({ page }) => {
    await openShell(page, ROOM, { theme, viewport })
    await navigateShell(page, `${ROOM}/requests`)
    const requests = page.getByTestId('classroom-join-request')
    await expect(requests).toHaveCount(3)
    await shot(page, `requests-${size}-${theme}`)
    await expect(requests.nth(0).getByTestId('person-byline')).toContainText('Asha Rao')
    await expect(requests.nth(1).getByTestId('person-byline')).toContainText('@ravi')
    await expect(requests.nth(2).getByTestId('person-byline')).toContainText('Member')
    // Addresses are only inside the closed "account" disclosure.
    await expect(page.locator('main')).not.toContainText(ADDRESS, { useInnerText: true })
    await requests.nth(2).getByText('Account').click()
    await expect(requests.nth(2).getByTestId('classroom-request-account')).toContainText('did:fixture:request-quiet')
    expect(await horizontalOverflow(page)).toEqual({ scrollers: [], outside: [] })
  })
}

test('settings and requests load on their own, without opening the classroom first', async ({ page }) => {
  await openShell(page, `${ROOM}/settings`, { viewport: DESKTOP })
  await expectNamed(page.getByTestId('classroom-settings-members'))
  await openShell(page, `${ROOM}/requests`, { viewport: DESKTOP })
  await expect(page.getByTestId('classroom-join-request')).toHaveCount(3)
})

test('someone with an invite can ask to join from the classroom list', async ({ page }) => {
  await openShell(page, '/classrooms', { viewport: DESKTOP })
  await page.getByRole('button', { name: 'Join with an invite' }).click()
  const dialog = page.getByRole('dialog')
  await expect(dialog).toBeVisible()
  await dialog.getByRole('textbox', { name: 'Invite' }).fill('not an invite')
  await dialog.getByRole('button', { name: 'Ask to join' }).click()
  await expect(dialog.getByRole('alert')).toBeVisible()
})

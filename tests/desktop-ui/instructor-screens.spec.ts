import { expect, test, type Page } from '@playwright/test'
import { PRIVATE_DID, TA_DID, type InstructorScreensCall } from './instructorScreensBackend'

// Instructor screens over `instructorScreensBackend.ts`: covers on every
// course list, one person search for the team and classroom invites, and the
// new course page. Each runs on a phone and a desktop, light and dark.
const DEVICES = { phone: { width: 360, height: 800 }, desktop: { width: 1280, height: 860 } } as const
type Device = keyof typeof DEVICES
const THEMES = ['light', 'dark'] as const
type Theme = typeof THEMES[number]

async function open(page: Page, path: string, device: Device, theme: Theme) {
  await page.setViewportSize(DEVICES[device])
  await page.emulateMedia({ colorScheme: theme, reducedMotion: 'reduce' })
  await page.goto(`/tests/desktop-ui/?screen=app-layout&locale=en&theme=${theme}&mode=instructor&call=off&instructorScreens&path=${encodeURIComponent(path)}`)
  await expect(page.getByRole('main').first()).toBeVisible({ timeout: 25_000 })
  await expect.poll(() => page.locator('html').evaluate(el => el.classList.contains('dark'))).toBe(theme === 'dark')
}

/** An in-page clipboard: WebKit has no clipboard permissions to grant. */
const fakeClipboard = (page: Page) => page.addInitScript(() => {
  let text = ''
  Object.defineProperty(navigator, 'clipboard', { configurable: true, value: {
    writeText: async (value: string) => { text = value },
    readText: async () => text,
  } })
})

const calls = (page: Page) => page.evaluate(() =>
  (window as unknown as { appLayoutFixture: { instructorCalls: InstructorScreensCall[] } }).appLayoutFixture.instructorCalls)

async function noSidewaysScroll(page: Page) {
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth)).toBe(true)
}

/** Every cover on the page is drawn: no empty placeholder boxes. */
async function everyCoverDrawn(page: Page, scope = page.locator('main')) {
  const thumbs = scope.locator('.course-thumb')
  await expect(thumbs.first()).toBeVisible()
  for (const thumb of await thumbs.all()) {
    if (!await thumb.isVisible()) continue
    await expect(thumb.locator('svg, img').first()).toBeAttached()
  }
}

for (const device of Object.keys(DEVICES) as Device[]) for (const theme of THEMES) {
  test.describe(`${device} ${theme}`, () => {
    test('My Courses shows a cover and status on every card, with filters and the examples row last', async ({ page }) => {
      await open(page, '/instructor/courses', device, theme)
      const cards = page.getByTestId('my-course')
      await expect(cards).toHaveCount(6)
      await everyCoverDrawn(page)
      await expect(page.getByTestId('assigned-courses')).toContainText('UX Design: Research to Prototype')
      await expect(page.getByTestId('assigned-courses')).toContainText('Teaching assistant')
      await expect(cards.filter({ hasText: 'Field botany' })).toContainText('Draft')
      await page.getByRole('button', { name: /^Drafts 3$/ }).click()
      await expect(cards).toHaveCount(3)
      await page.getByRole('button', { name: /^Published 3$/ }).click()
      await expect(cards).toHaveCount(3)
      const examples = page.getByTestId('example-loaders')
      await expect(examples).toBeVisible()
      const [cardsBottom, examplesTop] = await Promise.all([
        cards.last().evaluate(el => el.getBoundingClientRect().bottom),
        examples.evaluate(el => el.getBoundingClientRect().top),
      ])
      expect(examplesTop).toBeGreaterThan(cardsBottom)
      await noSidewaysScroll(page)
    })

    test('the dashboard lists courses with covers', async ({ page }) => {
      await open(page, '/instructor', device, theme)
      const rows = device === 'phone' ? page.getByTestId('instructor-course-card') : page.getByTestId('instructor-course-row')
      await expect(rows.first()).toBeVisible()
      await expect(rows.filter({ hasText: 'Field botany' }).locator('.course-thumb svg')).toBeAttached()
      if (device === 'phone') await expect(rows.first()).toContainText(/enrolled/)
      await noSidewaysScroll(page)
    })

    test('the inbox shows covers and names, and the course picker clears Refresh', async ({ page }) => {
      await open(page, '/instructor/inbox', device, theme)
      const heap = page.getByRole('link', { name: /Build a min-heap by hand/ })
      await expect(heap).toContainText('Motion Okafor')
      await expect(heap.locator('.course-thumb svg')).toBeAttached()
      await expect(page.locator('main')).not.toContainText('did:')
      const picker = page.locator('main select').first()
      const refresh = page.getByRole('button', { name: 'Refresh queue' })
      const [a, b] = await Promise.all([picker.boundingBox(), refresh.boundingBox()])
      const overlap = a && b && a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height
      expect(overlap).toBeFalsy()
      await noSidewaysScroll(page)
    })

    test('the teaching team finds people by name and adds a private profile by pasted ID', async ({ page }) => {
      await open(page, '/instructor/team?course=c-algo', device, theme)
      const team = page.getByTestId('team-staff')
      await expect(team).toContainText('Tom Lee')
      await expect(team).toContainText('Motion Okafor')
      await expect(page.locator('main')).not.toContainText('did:')
      const search = page.getByRole('searchbox', { name: 'Find a person' })
      await search.fill('asha')
      await expect(page.getByTestId('team-add')).toContainText('Asha Rao')
      await expect(page.getByTestId('team-add')).toContainText('@asha')
      await search.fill(`alexandria://invite/${PRIVATE_DID}`)
      const byId = page.getByTestId('person-by-id')
      await expect(byId).toContainText('Ravi Kumar')
      await expect(byId).toContainText('Private profile')
      await expect(page.locator('main')).not.toContainText(PRIVATE_DID)
      await byId.getByRole('button', { name: 'Add', exact: true }).click()
      await expect(team).toContainText('Ravi Kumar')
      expect((await calls(page)).find(c => c.command === 'course_staff_set_member')?.args)
        .toMatchObject({ courseId: 'c-algo', staffDid: PRIVATE_DID, role: 'teaching_assistant' })
      await noSidewaysScroll(page)
    })

    test('a staff member\'s ID is only copied from their menu', async ({ page }) => {
      await fakeClipboard(page)
      await open(page, '/instructor/team?course=c-algo', device, theme)
      await page.getByRole('button', { name: 'More for Motion Okafor' }).click()
      const menu = page.getByRole('menu')
      await expect(menu.getByRole('menuitemcheckbox', { name: /May release grades/ })).toBeVisible()
      await menu.getByRole('menuitem', { name: /Copy ID/ }).click()
      await expect(page.getByText('ID copied')).toBeVisible()
      expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(TA_DID)
      await page.keyboard.press('Escape')
      await expect(menu).toHaveCount(0)
      const reassign = page.locator('article select').first()
      await expect(reassign.locator('option', { hasText: 'Tom Lee' })).toHaveCount(1)
    })

    test('classroom settings invite a person by name and never show addresses', async ({ page }) => {
      await fakeClipboard(page)
      // From the classroom page, which exits the classroom when it closes.
      await open(page, '/classrooms/classroom-fixture', device, theme)
      await page.evaluate(() => (window as unknown as { appLayoutFixture: { navigate: (path: string) => Promise<void> } })
        .appLayoutFixture.navigate('/classrooms/classroom-fixture/settings'))
      await expect(page.locator('main')).toContainText('Algorithms club')
      await expect(page.locator('main')).toContainText('Fixture instructor')
      const invite = page.getByTestId('classroom-invite-card')
      const shared = await page.getByTestId('classroom-invite').inputValue()
      expect(shared).toMatch(/^alexandria-classroom:/)
      await invite.getByRole('searchbox', { name: 'Find a person' }).fill('ash')
      await invite.getByRole('listitem').filter({ hasText: 'Ashok Menon' }).getByRole('button', { name: 'Invite' }).click()
      await expect(invite).toContainText('Invite copied. Send it to Ashok Menon.')
      const message = await page.evaluate(() => navigator.clipboard.readText())
      expect(message).toContain('“Algorithms club”')
      expect(message).toContain('Join with an invite')
      expect(message).toContain(shared)
      await expect(page.locator('main')).not.toContainText('stake-')
      await noSidewaysScroll(page)
    })

    test('a new course starts from an outline and keeps Create in reach', async ({ page }) => {
      await open(page, '/instructor/composer/new?kind=course', device, theme)
      await expect(page.getByRole('radiogroup', { name: 'Start from' }).getByRole('radio')).toHaveCount(4)
      await expect(page.getByTestId('new-course-preview').locator('svg').first()).toBeAttached()
      const headerCreate = page.getByTestId('new-course-create')
      if (device === 'phone') await expect(headerCreate).toBeHidden()
      else await expect(headerCreate).toBeVisible()
      await page.getByRole('radio', { name: /From an outline/ }).click()
      await page.getByRole('textbox', { name: 'Paste your outline' }).fill('# Roots\n- Taproots\n- Fibrous roots\n# Leaves\n- Veins')
      await expect(page.getByTestId('new-course-start-panel')).toContainText('2 chapters · 3 lessons found')
      await page.getByLabel('Title').first().fill('Field botany II')
      await page.getByRole('button', { name: 'Create draft' }).filter({ visible: true }).click()
      await expect.poll(async () => (await calls(page)).filter(c => c.command === 'create_element').length).toBe(3)
      const made = await calls(page)
      expect(made.filter(c => c.command === 'create_chapter').map(c => (c.args?.req as { title: string }).title)).toEqual(['Roots', 'Leaves'])
      await noSidewaysScroll(page)
    })
  })
}

test('a new course can grow from one of your tutorials', async ({ page }) => {
  await open(page, '/instructor/composer/new?kind=course', 'desktop', 'light')
  await page.getByRole('radio', { name: /From a tutorial/ }).click()
  await page.getByRole('radio', { name: /Big-O in 8 Minutes/ }).click()
  await page.getByLabel('Title').first().fill('Algorithms, the long way')
  await page.getByTestId('new-course-create').click()
  await expect.poll(async () => (await calls(page)).find(c => c.command === 'copy_course_into_chapter')?.args)
    .toMatchObject({ sourceCourseId: 't-bigo' })
})

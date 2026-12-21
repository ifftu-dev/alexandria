import { expect as playwrightExpect, test, type FrameLocator, type Page } from '@playwright/test'
import { buildReviewHost, chooseSample, reviewPage, startReviewHost } from './reviewProfiles'

const expect = playwrightExpect.configure({ timeout: 20_000 })
// Each case starts three encrypted profiles and loopback peers.
test.describe.configure({ mode: 'default' })
let executable: string
test.beforeAll(async ({}, info) => {
  // A clean checkout may need to compile the native test binary.
  info.setTimeout(30 * 60_000)
  executable = await buildReviewHost()
})

async function enterInstructor(page: Page, phone: boolean) {
  await page.goto('/home')
  if (phone) await page.getByRole('button', { name: /account menu/i }).click()
  await page.getByRole('radio', { name: /instructor/i }).click()
  await expect(page).toHaveURL(/\/instructor(?:\/courses)?$/)
}

async function checkForReply(activity: FrameLocator, text: string) {
  await expect(async () => {
    await activity.locator('#refresh').click()
    await expect(activity.locator('#list')).toContainText(text, { timeout: 1_500 })
  }).toPass({ timeout: 45_000, intervals: [500, 1000, 2000] })
}

for (const width of [390, 1280]) {
  test(`publish, revise and release across three profiles at ${width}px`, { tag: '@native-review' }, async ({ browser }) => {
    test.setTimeout(300_000)
    const host = startReviewHost(executable)
    const pages: Page[] = []
    const phone = width < 640
    const feedback = 'Add centimetres beside the scale.'
    const note = 'Compare with the staff reference sample.'
    try {
      const { course, ta: staffDid } = await host.ready
      for (const role of ['author', 'learner', 'ta'] as const) pages.push(await reviewPage(browser, width, role, host))
      const [author, learner, ta] = pages as [Page, Page, Page]
      await enterInstructor(author, phone)
      const coursesNav = (phone ? author.locator('nav') : author.locator('aside')).getByText('My Courses', { exact: true })
      await coursesNav.click()
      await author.getByRole('link', { name: 'Field botany', exact: true }).click()
      await author.getByRole('button', { name: /Curriculum/ }).first().click()
      await author.locator('[data-outline-element]').filter({ hasText: 'Field notes' }).click()
      await author.getByTestId('irl-prompt-input').fill('Photograph the taproot and label the scale.')
      await author.getByTestId('irl-criterion-title-0').fill('Scale and units')
      await author.getByTestId('plugin-editor-save').click()
      await author.getByTestId('irl-open-preview').click()
      await chooseSample(author, 'Sample taproot')
      const preview = author.frameLocator('iframe')
      await preview.locator('#drop').click()
      await preview.locator('#send').click()
      await expect(author.getByTestId('irl-preview-reviewer-evidence')).toContainText('taproot.png')
      await author.getByTestId('irl-preview-reviewer-complete').click()
      await author.getByRole('button', { name: 'Done', exact: true }).click()
      await author.getByRole('button', { name: 'Review & publish', exact: true }).click()
      await author.getByRole('checkbox', { name: /I have reviewed/ }).check()
      await author.getByRole('button', { name: 'Review & publish', exact: true }).last().click()
      await author.getByRole('dialog').getByRole('button', { name: 'Publish', exact: true }).click()
      await expect(author.getByText('Your course is live')).toBeVisible()
      await host.call('learner', 'discover')
      await author.goto('/instructor/team?course=' + course)
      await author.getByRole('searchbox', { name: 'Find a person' }).fill(staffDid)
      await author.getByTestId('person-by-id').getByRole('button', { name: 'Add', exact: true }).click()
      await expect(author.getByTestId('team-staff')).toContainText('Teaching assistant')
      await expect(author.getByTestId('team-staff')).not.toContainText(staffDid)

      await learner.goto('/courses/' + course)
      await learner.getByRole('button', { name: 'Enroll', exact: true }).click()
      await learner.getByRole('button', { name: /^Continue learning$/i }).click()
      const activity = learner.frameLocator('iframe')
      await activity.getByRole('button', { name: 'Start attempt' }).click()
      await chooseSample(learner, 'Taproot 37')
      await activity.locator('#drop').click()
      await activity.getByText('Preview taproot.png', { exact: true }).click()
      await activity.getByRole('button', { name: 'Save submission' }).click()
      await expect(activity.locator('#list')).toContainText('Saved on this device')
      await host.call('learner', 'restart_learner')
      await learner.reload()
      await expect(activity.locator('#list')).toContainText('Submitted · completion pending')
      await host.call('learner', 'reconnect')
      await expect.poll(() => host.call('ta', 'course_staff_list_my_courses'), { timeout: 30_000 }).toEqual(expect.arrayContaining([expect.objectContaining({ course_id: course })]))
      await enterInstructor(ta, phone)
      await expect.poll(() => host.call('ta', 'instructor_inbox'), { timeout: 30_000 }).toHaveLength(1)
      await ta.goto('/instructor/inbox')
      await ta.getByRole('link', { name: /Claim and open/ }).click()
      await ta.getByRole('button', { name: /Inspect taproot.png/ }).click()
      await ta.getByRole('button', { name: 'Zoom in' }).click()
      const viewer = ta.getByRole('region', { name: 'Image viewport' })
      await viewer.evaluate(el => el.scrollTo(40, 0))
      await expect.poll(() => viewer.evaluate(el => el.scrollLeft)).toBe(40)
      await ta.getByRole('dialog').getByRole('button', { name: 'Close', exact: true }).click()
      if (phone) await ta.getByRole('button', { name: 'Rubric & feedback' }).click()
      await ta.getByRole('combobox', { name: 'Mark', exact: true }).selectOption('clear')
      await ta.getByRole('textbox', { name: 'Learner feedback' }).fill(feedback)
      await expect(ta.getByText('Draft saved', { exact: true })).toBeVisible()
      await ta.reload()
      await expect(ta.getByRole('textbox', { name: 'Learner feedback' })).toHaveValue(feedback)
      await expect(ta.getByRole('combobox', { name: 'Mark', exact: true })).toHaveValue('clear')
      if (phone) await ta.getByRole('button', { name: 'Evidence', exact: true }).click()
      await ta.getByRole('button', { name: /Inspect taproot.png/ }).click()
      await expect(ta.getByText('150%', { exact: true })).toBeVisible()
      await expect.poll(() => viewer.evaluate(el => el.scrollLeft)).toBe(40)
      await ta.getByRole('dialog').getByRole('button', { name: 'Close', exact: true }).click()
      if (phone) await ta.getByRole('button', { name: 'Rubric & feedback' }).click()
      await ta.getByLabel('Private staff note').fill(note)
      await ta.getByRole('button', { name: 'Add staff note' }).click()
      await expect(ta.getByText(note, { exact: false }).last()).toBeVisible()
      await ta.getByLabel('New revision deadline').fill('2099-12-01T12:00')
      await ta.getByRole('button', { name: 'Return for revision', exact: true }).click()
      await checkForReply(activity, feedback)
      await expect(activity.locator('#list')).not.toContainText(note)
      await activity.getByRole('button', { name: 'Start another attempt' }).click()
      await chooseSample(learner, 'Taproot 37 cm')
      await activity.locator('#drop').click()
      await activity.getByRole('button', { name: 'Save submission' }).click()
      await expect(activity.locator('#list')).toContainText('taproot-with-units.png')
      await expect.poll(() => host.call('author', 'instructor_inbox'), { timeout: 30_000 }).toHaveLength(1)
      await author.goto('/instructor/inbox')
      await author.getByRole('link', { name: /Open review/ }).click()
      if (phone) await author.getByRole('button', { name: 'Rubric & feedback' }).click()
      await author.getByRole('button', { name: 'Take over review' }).click()
      await author.getByRole('combobox', { name: 'Mark', exact: true }).selectOption('clear')
      await author.getByRole('textbox', { name: 'Learner feedback' }).fill('Units verified.')
      await author.getByRole('button', { name: 'Release grade', exact: true }).click()
      await checkForReply(activity, 'Activity complete')
      await expect(activity.locator('article')).toHaveCount(2)
      await expect(activity.locator('article').filter({ hasText: 'Attempt 1' })).toContainText(feedback)
      const revised = activity.locator('article').filter({ hasText: 'Attempt 2' })
      await expect(revised).toContainText('Score: 100%')
      await expect(revised).toContainText('taproot-with-units.png')
      await expect(activity.locator('#list')).not.toContainText(note)
    } finally {
      await Promise.all(pages.map(page => page.context().close()))
      await host.close()
    }
  })
}

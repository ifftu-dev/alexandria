import { expect, test, type Page } from '@playwright/test'
import { appTopBar, box, desktopSidebar, navigateShell, openShell, tabBar, THEMES } from './appShellHelpers'

const DESKTOP = { width: 1280, height: 800 }
const SMALL_PHONES = [{ width: 375, height: 667 }, { width: 360, height: 800 }] as const
const ALL = ['teach', 'family', 'hiring']
const START = { learn: '/home', teach: '/instructor/courses', family: '/guardian', hiring: '/interviews' }
const sideways = (page: Page) => page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth)
const accent = (page: Page) => page.evaluate(() => document.documentElement.dataset.accent ?? 'indigo')

for (const theme of THEMES) {
  test(`every workspace fits one sidebar at 1280×800, and each has its own colour (${theme})`, async ({ page }, info) => {
    await openShell(page, '/home', { theme, viewport: DESKTOP, workspaces: ALL, extra: '&skills=full' })
    const sidebar = desktopSidebar(page)
    await expect(sidebar.getByRole('navigation')).toHaveCount(1)
    const colours = new Set<string>()
    for (const id of ['learn', 'teach', 'family', 'hiring'] as const) {
      const heading = sidebar.getByTestId(`sidebar-workspace-${id}`)
      await heading.click()
      await expect(heading).toHaveAttribute('aria-expanded', 'true')
      await expect(sidebar.locator('[aria-expanded="true"][data-testid^="sidebar-workspace-"]')).toHaveCount(1)
      colours.add(await accent(page))
      await page.screenshot({ path: info.outputPath(`${theme}-${id}.png`) })

      // Rows follow one another, every label is whole, and the last is above the skill graph.
      const nav = sidebar.getByRole('navigation')
      const rows = await nav.getByRole('button').evaluateAll(buttons => buttons.map(button => {
        const label = button.querySelector('.sb-label')!
        const r = button.getBoundingClientRect()
        return { text: label.textContent, top: r.top, bottom: r.bottom, cut: label.scrollWidth > label.clientWidth + 1 }
      }))
      expect(rows.filter(row => row.cut)).toEqual([])
      for (let i = 1; i < rows.length; i++) expect(rows[i]!.top, rows[i]!.text ?? '').toBeGreaterThanOrEqual(rows[i - 1]!.bottom - 0.5)
      const bounds = (await box(nav))!
      const graph = sidebar.locator('[data-tour="skill-graph"]')
      const floor = await graph.count() ? (await box(graph))!.top : DESKTOP.height
      expect(bounds.bottom).toBeLessThanOrEqual(floor + 0.5)
      expect(await nav.evaluate(el => el.scrollHeight - el.clientHeight), `${id} menu fits`).toBeLessThanOrEqual(1)
      expect(await sideways(page)).toBeLessThanOrEqual(0)
    }
    expect(colours.size).toBe(4)
  })
}

test('a person with Learn alone sees one plain menu and a way to add more', async ({ page }) => {
  await openShell(page, '/home', { viewport: DESKTOP })
  const sidebar = desktopSidebar(page)
  await expect(sidebar.getByTestId('sidebar-workspace-learn')).toHaveCount(0)
  await sidebar.getByTestId('sidebar-add-workspace').click()
  await expect(page.getByTestId('workspace-switch-teach')).toBeVisible()
})

for (const locale of ['en', 'hi'] as const) {
  for (const viewport of SMALL_PHONES) {
    test(`phone tabs start with Learn, hold three to five and stay whole (${locale}, ${viewport.width})`, async ({ page }, info) => {
      for (const id of ['learn', 'teach', 'family', 'hiring'] as const) {
        for (const chatEntry of ['tab', 'hidden'] as const) {
          await openShell(page, START[id], { locale, viewport, chatEntry, workspaces: ALL, extra: `&workspace=${id}` })
          const bar = page.locator('nav').filter({ has: page.getByTestId('mobile-tab-more') })
          const tabs = bar.getByRole('button')
          const count = await tabs.count()
          expect(count, `${id}, ${chatEntry}`).toBeGreaterThanOrEqual(3)
          expect(count, `${id}, ${chatEntry}`).toBeLessThanOrEqual(5)
          if (id !== 'learn') await expect(tabs.first()).toHaveAttribute('data-testid', 'mobile-tab-ws:learn')
          for (const tab of await tabs.all()) {
            const b = (await box(tab))!
            expect(Math.min(b.width, b.height)).toBeGreaterThanOrEqual(44)
            expect(await tab.locator('span').first().evaluate(el => el.scrollWidth - el.clientWidth), `${id}: ${await tab.textContent()}`).toBeLessThanOrEqual(1)
          }
          expect(await sideways(page)).toBeLessThanOrEqual(0)
        }
        await page.screenshot({ path: info.outputPath(`${locale}-${id}.png`) })
      }
    })
  }
}

test('the Learn tab is the way back from Teach on a phone', async ({ page }) => {
  await openShell(page, '/instructor/courses', { viewport: SMALL_PHONES[1], instructor: true })
  await page.getByTestId('mobile-tab-ws:learn').click()
  await expect(appTopBar(page).getByRole('heading', { level: 1 })).toHaveText('Home')
  await expect(tabBar(page).getByRole('button').first()).toHaveText('Home')
  await expect.poll(() => accent(page)).toBe('indigo')
})

test('a screen opens without its workspace, which is offered once and never added by itself', async ({ page }) => {
  await openShell(page, '/interviews', { viewport: DESKTOP, persistSettings: true })
  const offer = page.getByTestId('workspace-offer')
  await expect(offer).toContainText('Hiring')
  await expect(page.getByTestId('sidebar-workspace-hiring')).toHaveCount(0)
  await offer.getByTestId('workspace-offer-decline').click()
  await expect(offer).toHaveCount(0)
  await openShell(page, '/interviews', { viewport: DESKTOP, persistSettings: true })
  await expect(page.getByRole('main').getByRole('heading').first()).toBeVisible()
  await expect(offer).toHaveCount(0)
})

test('with Learn alone, a candidate and a panelist reach their own part', async ({ page }) => {
  for (const path of ['/panel/seat-1', '/interview-call/room-1']) {
    await openShell(page, path, { viewport: DESKTOP, extra: '&roles=learner' })
    await expect(page.getByTestId('screen-unavailable')).toHaveCount(0)
    await expect(page.getByRole('main').first()).not.toBeEmpty()
  }
})

test('someone who does not teach opens Hiring\'s interviews', async ({ page }) => {
  await openShell(page, '/interviews', { viewport: DESKTOP, workspaces: ['hiring'], extra: '&roles=learner' })
  await expect(page.getByTestId('screen-unavailable')).toHaveCount(0)
  await expect(page.getByTestId('sidebar-workspace-hiring')).toHaveAttribute('aria-expanded', 'true')
})

test('accepting the offer adds the workspace and stays on the screen', async ({ page }) => {
  await openShell(page, '/interviews', { viewport: DESKTOP })
  await page.getByTestId('workspace-offer-add').click()
  await expect(page.getByTestId('sidebar-workspace-hiring')).toHaveAttribute('aria-expanded', 'true')
  await expect(page.getByTestId('workspace-offer')).toHaveCount(0)
  await expect.poll(() => accent(page)).toBe('sky')
})

test('a workspace grants nothing: without the right, the screen explains itself', async ({ page }) => {
  await openShell(page, '/instructor', { viewport: DESKTOP, workspaces: ALL, extra: '&roles=learner' })
  await expect(page.getByTestId('screen-unavailable')).toBeVisible()
  await navigateShell(page, '/guardian')
  await expect(page.getByTestId('screen-unavailable')).toBeVisible()
})

for (const [size, viewport] of [['phone', SMALL_PHONES[1]], ['desktop', DESKTOP]] as const) {
  test(`removing Teach lists what is waiting and goes ahead anyway (${size})`, async ({ page }, info) => {
    await openShell(page, '/settings/workspaces', { viewport, instructor: true, extra: '&teachingSeeds' })
    await page.evaluate(() => {
      const api = (window as unknown as { __TAURI_INTERNALS__: { invoke: (cmd: string, args?: unknown) => Promise<unknown> } }).__TAURI_INTERNALS__
      const invoke = api.invoke
      api.invoke = async (cmd, args) => cmd === 'instructor_inbox' ? Array.from({ length: 30 }, (_, i) => ({ id: String(i) })) : invoke(cmd, args)
    })
    const row = page.getByTestId('workspace-row-teach')
    await expect(row.getByText('Customize').filter({ visible: true })).toHaveCount(1)
    expect((await box(row))!.height).toBeLessThan(size === 'phone' ? 130 : 80)
    await page.getByTestId('workspace-switch-teach').click()
    const dialog = page.getByRole('dialog')
    await expect(dialog).toContainText('30')
    await expect(dialog.getByRole('link')).not.toHaveCount(0)
    await page.screenshot({ path: info.outputPath(`remove-${size}.png`) })
    await dialog.getByRole('button', { name: 'Remove', exact: false }).click()
    await expect(dialog).toHaveCount(0)
    await expect(page.getByTestId('workspace-switch-teach')).not.toBeChecked()
    // The work is still there, and still opens.
    await navigateShell(page, '/instructor/inbox')
    await expect(page.getByTestId('screen-unavailable')).toHaveCount(0)
    await expect(page.getByTestId('workspace-offer')).toContainText('Teach')
  })
}

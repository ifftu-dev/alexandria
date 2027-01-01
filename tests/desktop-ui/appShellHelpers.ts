import { expect, type Locator, type Page } from '@playwright/test'
import type { AppLocale } from '../../src/locales/meta'
import type { ApplicationsScenario } from './applicationsBackend'

// Shared by the phone chrome specs: open a route inside the real AppLayout
// (`?screen=app-layout`, over `motionBackend`) and measure the app's own
// chrome from rendered boxes. Nothing here reads class names.

export const PHONES = [{ width: 390, height: 844 }, { width: 360, height: 800 }] as const
export const THEMES = ['light', 'dark'] as const
export type Theme = typeof THEMES[number]

export interface ShellOptions {
  locale?: AppLocale
  instructor?: boolean
  /** Open as a parent, in Family (default: Learn). */
  guardian?: boolean
  /** Every workspace added on this device (default: the open one). */
  workspaces?: string[]
  theme?: Theme
  viewport?: { width: number, height: number }
  /** Whether this device is in the fixture's live tutoring call (default: only on call routes). */
  call?: boolean
  /** A stored motion preference; omitted, the shell starts no motion setting. */
  motion?: 'system' | 'reduced' | 'off'
  /** Persist fixture settings overrides in sessionStorage across reloads/remounts. */
  persistSettings?: boolean
  /** A stored `ui.chat_entry` choice; omitted, the raised Ask tab (the default). */
  chatEntry?: 'tab' | 'search' | 'floating' | 'hidden'
  /** A stored `ui.home_card_layout` choice; omitted, side by side (the default). */
  homeLayout?: 'row' | 'stacked'
  /** Finish the enrolled course's first reading, so it shows progress. */
  started?: boolean
  /** Give the fixture courses the demo world's cover artwork. */
  covers?: boolean
  /** Replace the discussion feed: a full one, or nothing at all. */
  community?: 'filled' | 'empty'
  /** Extra query string appended to the fixture URL (`&key=value…`). */
  extra?: string
  /** See `opportunitiesBackend.ts`. */
  opportunities?: 'filled' | 'empty' | 'failed' | 'gone' | 'offline'
  /** See `applicationsBackend.ts`; needs `opportunities: 'filled'`. */
  applications?: ApplicationsScenario
}

async function expectShellPath(page: Page, path: string) {
  await expect.poll(() => page.evaluate(expected => {
    const actual = (window as unknown as { appLayoutFixture?: { path: () => string } }).appLayoutFixture?.path()
    // An unqualified player entry immediately names its selected lesson.
    return expected.startsWith('/learn/') && !expected.includes('?')
      ? actual?.split('?')[0]
      : actual
  }, path), { timeout: 25000 }).toBe(path)
}

/** Open `path` in the shell at `viewport`, in `theme`, and wait for the route to render. */
export async function openShell(page: Page, path: string, { theme = 'light', locale = 'en', viewport, instructor = false, guardian = false, workspaces, motion, persistSettings = false, chatEntry, homeLayout, started = false, covers = false, community, opportunities, applications, extra = '', call = /^\/(tutoring|interview-call)\//.test(path) }: ShellOptions = {}) {
  if (viewport) await page.setViewportSize(viewport)
  // The shell's default theme follows the OS when the profile mounts.
  await page.emulateMedia({ colorScheme: theme })
  await page.goto(`/tests/desktop-ui/?screen=app-layout&locale=${locale}&theme=${theme}&workspace=${instructor ? 'teach' : guardian ? 'family' : 'learn'}${workspaces ? `&workspaces=${workspaces.join(',')}` : ''}${call ? '' : '&call=off'}${motion ? `&motion=${motion}` : ''}${persistSettings ? '&persistSettings=1' : ''}${chatEntry ? `&chatEntry=${chatEntry}` : ''}${homeLayout ? `&homeLayout=${homeLayout}` : ''}${started ? '&started' : ''}${covers ? '&covers' : ''}${community ? `&community=${community}` : ''}${opportunities ? `&opportunities=${opportunities}` : ''}${applications ? `&applications=${applications}` : ''}${extra}&path=${encodeURIComponent(path)}`)
  await expectShellPath(page, path)
  await expect(page.getByRole('main').first()).toBeVisible()
  await expect.poll(() => page.locator('html').evaluate(el => el.classList.contains('dark'))).toBe(theme === 'dark')
}

/** Navigate inside the open shell, as a router push. */
export async function navigateShell(page: Page, path: string) {
  await page.evaluate(path => (window as unknown as { appLayoutFixture: { navigate: (path: string) => Promise<unknown> } }).appLayoutFixture.navigate(path), path)
  await expectShellPath(page, path)
}

/** Pick an option of a drawn radio group by its picture or label, as a pointer does. */
export async function pickOption(option: Locator) {
  await option.locator('xpath=ancestor::label').click()
  await expect(option).toBeChecked()
}

/** The app top bar: the shell's banner landmark. */
export const appTopBar = (page: Page) => page.getByRole('banner')

/** The desktop sidebar: the aside landmark holding the workspaces. */
export const desktopSidebar = (page: Page) => page.locator('aside').filter({ has: page.getByRole('navigation') }).first()

/** The phone tab bar: the navigation landmark that always ends with the More tab. */
export const tabBar = (page: Page) => page.getByRole('navigation').filter({ has: page.getByRole('button', { name: 'More', exact: true }) })

// Content meets the dock. The visible bar floats inside it, with room above
// for Ask and a minimum gap below when the OS supplies no gesture inset.
export const phoneDock = (page: Page) => page.locator('.mobile-dock')
export const PHONE_BAR_HEIGHT = 55
export const PHONE_DOCK_HEIGHT = 14 + PHONE_BAR_HEIGHT + 10

/** The routed page's root element, inside the shell's content area. */
export const routeRoot = (page: Page) => page.locator('main > div > :first-child')

export interface Box { top: number, bottom: number, left: number, right: number, width: number, height: number }

/** A rendered box, or null when the element is absent or not displayed. */
export async function box(target: Locator): Promise<Box | null> {
  if (await target.count() === 0) return null
  return target.first().evaluate(el => {
    const rect = el.getBoundingClientRect()
    if (!rect.width && !rect.height) return null
    return { top: rect.top, bottom: rect.bottom, left: rect.left, right: rect.right, width: rect.width, height: rect.height }
  })
}

/** Whether the element is displayed with a size (absent and `display: none` both count as not shown). */
export const shown = async (target: Locator) => (await box(target)) !== null

/**
 * Persistent chrome around `content`: the viewport height above its top edge
 * and below its bottom edge, in px. `content` is whatever region the page
 * gives to content (the scroller, the call stage); chrome is everything else.
 */
export async function chromeAround(page: Page, content: Locator) {
  const height = page.viewportSize()!.height
  const rect = await box(content)
  if (!rect) throw new Error('the content region is not shown')
  const top = Math.max(0, rect.top)
  const bottom = Math.max(0, height - Math.min(height, rect.bottom))
  return { top, bottom, total: top + bottom }
}

/**
 * The lesson player's chrome while its bars overlay the lesson (reading mode
 * in a phone text lesson): the viewport height its header and footer cover
 * at the top and the bottom, in px, from their rendered boxes.
 */
export async function playerChrome(page: Page) {
  return page.evaluate(() => {
    const height = window.innerHeight
    const rect = (selector: string) => document.querySelector(selector)?.getBoundingClientRect()
    const header = rect('[data-player-header]')
    const footer = rect('[data-player-footer]')
    const top = header ? Math.max(0, Math.min(height, header.bottom) - Math.max(0, header.top)) : 0
    const bottom = footer ? Math.max(0, Math.min(height, footer.bottom) - Math.max(0, footer.top)) : 0
    return { top, bottom, total: top + bottom }
  })
}

/** No element in the page reaches past the viewport's sides, and nothing scrolls sideways. */
export async function horizontalOverflow(page: Page) {
  return page.evaluate(() => {
    const width = document.documentElement.clientWidth
    const scrollers = [document.documentElement, document.body, ...document.querySelectorAll('main, main *')]
      .filter(el => {
        if (el.scrollWidth <= el.clientWidth + 1) return false
        if (el === document.documentElement || el === document.body) return true
        const overflowX = getComputedStyle(el).overflowX
        return overflowX === 'auto' || overflowX === 'scroll'
      })
    const outside = [...document.querySelectorAll('#app *')].filter(el => {
      const rect = el.getBoundingClientRect()
      return rect.width > 0 && rect.height > 0 && (rect.right > width + 1 || rect.left < -1) && !el.closest('[aria-hidden="true"]')
    })
    return { scrollers: scrollers.map(el => el.tagName), outside: outside.slice(0, 5).map(el => el.outerHTML.slice(0, 120)) }
  })
}

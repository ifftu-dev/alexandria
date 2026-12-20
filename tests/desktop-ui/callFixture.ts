import { expect, type Page } from '@playwright/test'
import type { CallSeat } from './callBackend'

// Opens the call fixture (`?screen=call`, see `callBackend.ts`) and reads what
// the person sees. Shared by the interview call specs.

export interface CallOptions {
  seat?: CallSeat
  locale?: 'en' | 'ur'
  /** People in the call, this device included. */
  people?: number
  /** Transcript segments already said. */
  transcript?: number
  collapsed?: boolean
  voiceChecks?: boolean
  /** The candidate is running the integrity check. */
  checks?: boolean
  /** Everyone but this device has yet to send their choices. */
  choicesPending?: boolean
  theme?: 'light' | 'dark'
  viewport?: { width: number, height: number }
}

export const PHONE = { width: 390, height: 844 }
export const SMALL_PHONE = { width: 360, height: 800 }
/** A desktop window with the inline-end drawer. */
export const NARROW_DESKTOP = { width: 1100, height: 800 }
export const DESKTOP = { width: 1440, height: 900 }
export const VIEWPORTS = { phone: PHONE, 'small phone': SMALL_PHONE, 'narrow desktop': NARROW_DESKTOP, desktop: DESKTOP }

/** The fixture's record of what the page asked the host and the browser for. */
export interface CallRecord {
  calls: string[]
  unexpected: string[]
  forbidden: string[]
  media: string[]
}

/**
 * Open a live call and wait until every participant's tile is on the stage
 * with its placeholder video sent.
 */
export async function openCall(page: Page, options: CallOptions = {}) {
  const { seat = 'own', people = 2, transcript = 0, theme = 'light', viewport = DESKTOP } = options
  const requests: string[] = []
  page.on('request', request => requests.push(request.url()))
  await page.setViewportSize(viewport)
  await page.goto(`/tests/desktop-ui/?screen=call&seat=${seat}&people=${people}&transcript=${transcript}&theme=${theme}&collapsed=${!!options.collapsed}&voiceChecks=${!!options.voiceChecks}&checks=${!!options.checks}&choicesPending=${!!options.choicesPending}&locale=${options.locale ?? 'en'}`)
  await expect(stage(page).getByRole('article')).toHaveCount(people, { timeout: 15_000 })
  // Send the frames until every tile shows one: the page may still be
  // installing its listeners when the tiles first appear. Match by name so
  // the microphone icon inside each tile is not counted as a video frame.
  const names = await page.evaluate(() =>
    (window as unknown as { callFixture: { people: { name: string, video: boolean }[] } }).callFixture.people
      .filter(person => person.video)
      .map(person => person.name),
  )
  await expect.poll(async () => {
    await page.evaluate(() => (window as unknown as { callFixture: { showVideo: () => void } }).callFixture.showVideo())
    let shown = 0
    for (const name of names) shown += await stage(page).getByRole('img', { name }).count()
    return shown
  }).toBe(names.length)
  // The sidebar folds to its rail once the call is live, sliding the content
  // area left over a few hundred milliseconds. Wait until the content area
  // holds still for a frame, so layout reads come from the resting call.
  await expect.poll(() => page.locator('main').first().evaluate(main => new Promise<boolean>((resolve) => {
    const before = main.getBoundingClientRect()
    requestAnimationFrame(() => {
      const after = main.getBoundingClientRect()
      resolve(after.x === before.x && after.width === before.width)
    })
  }))).toBe(true)
  const origin = new URL(page.url()).origin
  return {
    /** Requests that left the dev server (data URLs aside). */
    offOrigin: () => requests.filter(url => !url.startsWith('data:') && new URL(url).origin !== origin),
  }
}

/** What the fixture recorded. */
export function callRecord(page: Page): Promise<CallRecord> {
  return page.evaluate(() => {
    const { calls, unexpected, forbidden, media } = (window as unknown as { callFixture: CallRecord }).callFixture
    return { calls: [...calls], unexpected: [...unexpected], forbidden: [...forbidden], media: [...media] }
  })
}

export const stage = (page: Page) => page.getByTestId('video-grid')
export const controlBar = (page: Page) => page.getByTestId('call-controls')
export const transcriptList = (page: Page) => page.getByTestId('call-transcript')

/** Whether the element scrolls inside itself: it holds more than it shows, and lets it scroll. */
export function scrollsInside(page: Page, testId: string) {
  return page.getByTestId(testId).evaluate((element) => {
    const overflow = getComputedStyle(element).overflowY
    return element.clientHeight > 0 && element.scrollHeight > element.clientHeight + 1 && (overflow === 'auto' || overflow === 'scroll')
  })
}

/** Ancestors of the element that scroll: each would carry it off the screen. */
export function scrollingAncestors(page: Page, testId: string) {
  return page.getByTestId(testId).evaluate((element) => {
    const scrolling: string[] = []
    for (let node = element.parentElement; node; node = node.parentElement) {
      const overflow = getComputedStyle(node).overflowY
      const scrollable = overflow === 'auto' || overflow === 'scroll' || node === document.scrollingElement
      if (scrollable && node.scrollHeight > node.clientHeight + 1) scrolling.push(`${node.tagName.toLowerCase()} (${node.scrollHeight} in ${node.clientHeight})`)
    }
    return scrolling
  })
}

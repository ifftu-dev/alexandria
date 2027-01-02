import { expect, test } from '@playwright/test'
import urLearn from '../../src/locales/ur/learn.json' with { type: 'json' }
import urNotes from '../../src/locales/ur/notes.json' with { type: 'json' }
import urCommon from '../../src/locales/ur/common.json' with { type: 'json' }
import urChat from '../../src/locales/ur/chat.json' with { type: 'json' }
import { PHONES, THEMES, box, chromeAround, horizontalOverflow, openShell, playerChrome } from './appShellHelpers'

for (const viewport of PHONES) {
  for (const theme of THEMES) {
    test(`course reading space and outline at ${viewport.width} in ${theme}`, async ({ page }) => {
      await openShell(page, '/learn/course-sorting', { viewport, theme })
      const body = page.locator('[data-lesson-body]')
      const outline = page.getByRole('button', { name: /Open chapters/ })
      const leave = page.getByRole('button', { name: 'Back to course' })
      await expect(body).toBeVisible()
      expect((await box(leave))!.width).toBeGreaterThanOrEqual(44)
      expect((await box(leave))!.height).toBeGreaterThanOrEqual(44)
      expect((await box(outline))!.height).toBeGreaterThanOrEqual(44)
      await expect(outline).toHaveText(/Bubble sort/)
      await expect(page.getByText('Bubble sort', { exact: true }).filter({ visible: true })).toHaveCount(1)
      await expect(page.getByRole('progressbar', { name: 'Course progress' })).toHaveCount(1)
      await expect(body.getByText('Course progress')).toBeHidden()
      await expect(body.getByText('Reading', { exact: true })).toBeVisible()
      await expect(body.getByRole('link', { name: 'Sorting' })).toBeVisible()
      // A text lesson: the bars overlay the lesson (reading mode).
      const chrome = await playerChrome(page)
      expect(chrome.top).toBe(56)
      expect(chrome.total).toBeLessThanOrEqual(105)
      await outline.click()
      await page.getByRole('button', { name: 'Close chapters' }).click()
      await leave.click()
      await expect(page.getByRole('heading', { name: 'Sorting algorithms' }).first()).toBeVisible()
    })
  }
}

for (const theme of THEMES) {
  test(`lesson actions share the footer at 360 in ${theme}`, async ({ page }, testInfo) => {
    const viewport = { width: 360, height: 800 }
    await openShell(page, '/learn/course-sorting', { viewport, theme })
    const chat = page.getByRole('button', { name: 'Open chat', exact: true })
    const tutor = page.getByRole('button', { name: 'Open lesson tutor' })
    await expect(tutor).toBeVisible()
    await expect(chat).toHaveCount(1)
    expect((await playerChrome(page)).bottom).toBe(49)
    const footerStart = viewport.height - 49
    const names = ['Take a note', 'Open chat', 'Open lesson tutor', 'More lesson actions', 'Mark complete', 'Previous', 'Next']
    const boxes = await Promise.all(names.map(name => box(page.getByRole('button', { name, exact: true }))))
    let end = 0
    for (const rect of boxes) {
      expect(rect!.width).toBeGreaterThanOrEqual(44)
      expect(rect!.height).toBeGreaterThanOrEqual(44)
      expect(rect!.top).toBeGreaterThanOrEqual(footerStart)
      expect(rect!.bottom).toBeLessThanOrEqual(viewport.height)
      expect(rect!.left).toBeGreaterThanOrEqual(end)
      end = rect!.right
    }
    expect(end).toBeLessThanOrEqual(viewport.width)
    await page.screenshot({ path: testInfo.outputPath('phone-footer.png') })
    await chat.click()
    await page.getByRole('button', { name: 'Close chat' }).click()
    await tutor.click()
    await expect(page.getByRole('dialog')).toContainText('Lesson tutor')
    await page.getByRole('dialog').getByRole('button', { name: 'Close', exact: true }).click()
    await page.getByRole('button', { name: 'More lesson actions', exact: true }).click()
    await page.getByRole('button', { name: 'Feedback', exact: true }).click()
    await expect(page.getByRole('dialog', { name: 'Share lesson feedback' })).toBeVisible()
    await page.getByRole('button', { name: 'Cancel' }).click()
    await page.getByRole('button', { name: 'Mark complete' }).click()
    await expect(page.getByRole('button', { name: /Open chapters.*Insertion sort/ })).toBeVisible()
    await page.getByRole('button', { name: 'Previous' }).click()
    await expect(page.getByRole('progressbar', { name: 'Course progress' })).toHaveText('1/3')
    await expect(page.getByText(/^1\s*\/\s*3$/).filter({ visible: true })).toHaveCount(1)
    // Off the player, the floating button (when chosen) is the chat entry.
    await openShell(page, '/home', { viewport, theme, chatEntry: 'floating' })
    await expect(chat).toBeVisible()
    expect(await chat.evaluate(el => getComputedStyle(el).position)).toBe('fixed')
  })
}

for (const viewport of PHONES) {
  for (const theme of THEMES) {
    test(`tutorial reading space and outline at ${viewport.width} in ${theme}`, async ({ page }) => {
      await openShell(page, '/learn/tutorial-recursion', { viewport, theme })
      const body = page.locator('[data-lesson-body]')
      await expect(body).toBeVisible()
      expect(await chromeAround(page, body)).toEqual({ top: 56, bottom: 49, total: 105 })
      await expect(page.getByText('The base case', { exact: true }).filter({ visible: true })).toHaveCount(1)
      await page.getByRole('button', { name: /Open chapters.*The base case/ }).click()
      await page.getByRole('button', { name: 'The base case', exact: true }).click()
      await page.getByRole('button', { name: 'Back to course' }).click()
      await expect(page.getByRole('heading', { name: 'Recursion in ten minutes' }).first()).toBeVisible()
    })
  }
}

for (const viewport of [{ width: 360, height: 800 }, { width: 740, height: 360 }]) {
  test(`Urdu lesson controls fit and run right to left at ${viewport.width}`, async ({ page }) => {
    await openShell(page, '/learn/course-sorting', { viewport, locale: 'ur' })
    const labels = urLearn.player
    const names = [urNotes.dock.take, urChat.panel.open, labels.tutorOpen, labels.moreActions, labels.markComplete, labels.previous, urCommon.actions.next]
    let edge = viewport.width
    for (const name of names) {
      const control = page.getByRole('button', { name, exact: true })
      await expect(control).toBeVisible()
      const rect = (await box(control))!
      expect(rect.width).toBeGreaterThanOrEqual(44)
      expect(rect.height).toBeGreaterThanOrEqual(44)
      expect(rect.right).toBeLessThanOrEqual(edge)
      expect(rect.bottom).toBeLessThanOrEqual(viewport.height)
      edge = rect.left
    }
    expect(edge).toBeGreaterThanOrEqual(0)
    expect(await horizontalOverflow(page)).toEqual({ scrollers: [], outside: [] })
  })
}

for (const viewport of [{ width: 900, height: 700 }, { width: 1280, height: 800 }]) {
  test(`desktop keeps the element heading and course progress at ${viewport.width}`, async ({ page }) => {
    await openShell(page, '/learn/course-sorting', { viewport })
    const body = page.locator('[data-lesson-body]')
    await expect(body.getByRole('heading', { name: 'Bubble sort' })).toBeVisible()
    await expect(body.getByText('Course progress')).toBeVisible()
    const prev = page.getByRole('button', { name: 'Previous' })
    const next = page.getByRole('button', { name: 'Next' })
    const markComplete = page.getByRole('button', { name: 'Mark complete' })
    const footer = page.locator('[data-player-footer]')
    const [prevBox, nextBox, completeBox, footerBox] = await Promise.all([box(prev), box(next), box(markComplete), box(footer)])
    expect(prevBox!.height).toBe(32)
    expect(nextBox!.height).toBe(32)
    expect(completeBox!.height).toBe(32)
    const stepperMid = (prevBox!.left + nextBox!.right) / 2
    const footerMid = (footerBox!.left + footerBox!.right) / 2
    expect(Math.abs(stepperMid - footerMid)).toBeLessThanOrEqual(2)
    const tutor = page.getByRole('button', { name: 'Open lesson tutor' })
    // The tutor sits in the lesson bar, clear of the lesson text and of every other control there.
    await expect(tutor).toHaveCount(1)
    await expect(tutor).toHaveAttribute('title', 'Open lesson tutor')
    const tutorBox = (await box(tutor))!
    expect(tutorBox.width).toBe(32)
    expect(tutorBox.height).toBe(32)
    expect(tutorBox.top).toBeGreaterThanOrEqual(footerBox!.top)
    expect(tutorBox.bottom).toBeLessThanOrEqual(footerBox!.bottom)
    expect(tutorBox.top).toBeGreaterThanOrEqual((await box(body))!.bottom)
    const controls = (await footer.getByRole('button').evaluateAll(buttons => buttons.map(button => button.getBoundingClientRect().toJSON() as DOMRect)))
      .filter(rect => rect.width > 0).sort((a, b) => a.left - b.left)
    expect(controls.length).toBeGreaterThanOrEqual(4)
    controls.slice(1).forEach((rect, i) => expect(rect.left).toBeGreaterThanOrEqual(controls[i]!.right))
    await openShell(page, '/learn/tutorial-recursion', { viewport })
    await expect(page.locator('[data-lesson-body]')).toBeVisible()
    await expect(page.getByRole('button', { name: /Open chapters/ })).toBeHidden()
  })
}

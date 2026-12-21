import { expect, test } from '@playwright/test'
import { openShell } from './appShellHelpers'

for (const mode of ['overlay', 'resize'] as const) {
  test(`feedback comment and controls fit above the ${mode} keyboard and release focus before dismissal`, async ({ page }) => {
    const viewport = { width: 390, height: 844 }
    const visibleHeight = 382
    await openShell(page, '/learn/course-sorting', { viewport, theme: 'dark', motion: 'off' })
    await page.evaluate(async () => {
      // app-layout mounts without the mobile main.ts bootstrap.
      const path = '/src/utils/keyboardViewport.ts'
      const { installKeyboardViewport } = await import(path)
      installKeyboardViewport()
      document.documentElement.style.setProperty('--sat', '47px')
    })
    // Feedback lives in the lesson overflow menu.
    await page.getByRole('button', { name: 'More lesson actions', exact: true }).click()
    await page.getByRole('button', { name: 'Feedback', exact: true }).click()
    const dialog = page.getByRole('dialog', { name: 'Share lesson feedback' })
    await expect(dialog.getByRole('button', { name: 'Rate 1 out of 5' })).toBeFocused()
    await dialog.getByRole('button', { name: 'Rate 4 out of 5' }).click()
    const comment = dialog.getByRole('textbox')
    const send = dialog.getByRole('button', { name: 'Send feedback' })
    await comment.fill('My comment')
    if (mode === 'resize') {
      await page.setViewportSize({ width: viewport.width, height: visibleHeight })
    } else {
      await page.evaluate(height => {
        const vv = window.visualViewport!
        Object.defineProperty(vv, 'height', { configurable: true, value: height })
        vv.dispatchEvent(new Event('resize'))
      }, visibleHeight)
    }
    await expect(page.locator('html')).toHaveClass(/keyboard-open/)
    await expect(comment).toBeFocused()
    await expect(comment).toHaveValue('My comment')
    await expect.poll(async () => (await dialog.boundingBox())!.y).toBeGreaterThanOrEqual(46)
    await expect.poll(() => comment.evaluate(el => {
      const field = el.getBoundingClientRect()
      const body = el.closest('[data-modal-body]')!.getBoundingClientRect()
      return field.top >= body.top - 1 && field.bottom <= body.bottom + 1
    })).toBe(true)
    const button = (await send.boundingBox())!
    expect(button.y + button.height).toBeLessThanOrEqual(visibleHeight)
    await expect(send).toBeEnabled()
    await comment.evaluate(el => el.addEventListener('blur', () => {
      document.body.dataset.editorBlurred = String(el.isConnected)
    }, { once: true }))
    if (mode === 'overlay') {
      // Escape closes the modal without moving focus to a button first.
      await page.keyboard.press('Escape')
    } else {
      await send.click()
      await expect(dialog.getByText('Thanks for the feedback')).toBeVisible()
      await dialog.getByRole('button', { name: 'Done' }).click()
    }
    await expect(dialog).toBeHidden()
    await expect(page.locator('body')).toHaveAttribute('data-editor-blurred', 'true')
    if (mode === 'resize') {
      await page.setViewportSize(viewport)
    } else {
      // The iOS accessory may linger after the software keyboard retracts.
      await page.evaluate(() => {
        const vv = window.visualViewport!
        Object.defineProperty(vv, 'height', { configurable: true, value: 790 })
        vv.dispatchEvent(new Event('resize'))
      })
      await expect(page.locator('#app')).toHaveCSS('height', '790px')
      await expect.poll(async () => {
        const mark = (await page.getByRole('button', { name: 'Mark complete' }).boundingBox())!
        return mark.y + mark.height
      }).toBeLessThanOrEqual(790)
      await page.evaluate(() => {
        Reflect.deleteProperty(window.visualViewport!, 'height')
        window.visualViewport!.dispatchEvent(new Event('resize'))
      })
    }
    await expect(page.locator('html')).not.toHaveClass(/keyboard-open/)
    await expect(page.locator('#app')).toHaveCSS('height', '844px')
    await page.getByRole('button', { name: 'Mark complete' }).click()
    await expect(page.getByRole('button', { name: /Open chapters.*Insertion sort/ })).toBeVisible()
  })
}

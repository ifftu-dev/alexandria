import { expect, test } from '@playwright/test'
import { navigateShell, openShell, THEMES } from './appShellHelpers'

const presets = {
  lime: 'rgb(192, 252, 4)',
  magenta: 'rgb(234, 2, 126)',
  electric: 'rgb(54, 1, 251)',
  orange: 'rgb(255, 85, 0)',
  black: 'rgb(0, 0, 0)',
}

for (const theme of THEMES) {
  test('selects and saves readable highlight colours in ' + theme + ' mode', async ({ page }) => {
    await openShell(page, '/settings/personalization', {
      theme,
      viewport: theme === 'light' ? { width: 390, height: 844 } : { width: 1280, height: 800 },
      persistSettings: true,
    })

    const root = page.locator('html')
    const preview = page.getByTestId('appearance-preview')
    const primary = preview.getByRole('button', { name: 'Continue lesson' })

    for (const [id, swatch] of Object.entries(presets)) {
      const option = page.getByTestId('appearance-accent-' + id)
      await expect(option.locator('span').first()).toHaveCSS('background-color', swatch)
      await option.click()
      await expect(option).toHaveAttribute('aria-pressed', 'true')
      await expect(root).toHaveAttribute('data-accent', id)
      await expect(primary).toHaveCSS(
        'background-color',
        id === 'black' && theme === 'dark' ? 'rgb(244, 244, 245)' : swatch,
      )
      const contrast = await primary.evaluate(button => {
        const context = document.createElement('canvas').getContext('2d')
        if (!context) throw new Error('Canvas unavailable')
        const linear = (value: number) => {
          const channel = value / 255
          return channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4
        }
        const luminance = (color: string) => {
          context.fillStyle = color
          context.fillRect(0, 0, 1, 1)
          const [red = 0, green = 0, blue = 0] = context.getImageData(0, 0, 1, 1).data
          return linear(red) * 0.2126 + linear(green) * 0.7152 + linear(blue) * 0.0722
        }
        const style = getComputedStyle(button)
        const lightness = [luminance(style.color), luminance(style.backgroundColor)]
        return (Math.max(...lightness) + 0.05) / (Math.min(...lightness) + 0.05)
      })
      expect(contrast, 'Primary button contrast for ' + id).toBeGreaterThanOrEqual(4.5)
    }

    await navigateShell(page, '/home')
    await expect(root).toHaveAttribute('data-accent', 'black')
    await navigateShell(page, '/settings/personalization')
    await page.getByTestId('appearance-accent-lime').click()
    await expect(root).toHaveAttribute('data-accent', 'lime')

    await page.reload()
    await expect(root).toHaveAttribute('data-accent', 'lime')
    await expect(page.getByTestId('appearance-accent-lime')).toHaveAttribute('aria-pressed', 'true')
    await page.getByTestId('appearance-reset-btn').click()
    await expect(page.getByTestId('appearance-accent-indigo')).toHaveAttribute('aria-pressed', 'true')
    await expect(root).not.toHaveAttribute('data-accent', /./)
  })
}

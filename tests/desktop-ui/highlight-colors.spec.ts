import { expect, test, type Locator } from '@playwright/test'
import { navigateShell, openShell, pickOption, THEMES } from './appShellHelpers'

const presets = {
  lime: 'rgb(192, 254, 4)',
  magenta: 'rgb(234, 2, 126)',
  electric: 'rgb(63, 1, 251)',
  orange: 'rgb(255, 92, 0)',
  black: 'rgb(0, 0, 0)',
}

for (const theme of THEMES) {
  test('selects and saves readable highlight colours in ' + theme + ' mode', async ({ page }) => {
    await openShell(page, '/settings/workspaces/learn', {
      theme,
      viewport: theme === 'light' ? { width: 390, height: 844 } : { width: 1280, height: 800 },
      persistSettings: true,
    })

    const root = page.locator('html')
    // A real primary button on the page, and the highlight panel of the sample Home.
    const primary = page.getByRole('group', { name: 'Motion' }).getByRole('button', { name: 'System' })
    const panel = page.getByTestId('appearance-preview').locator('.ap-hero')
    const swatchOf = (option: Locator) => option.locator('xpath=following-sibling::span')

    for (const [id, swatch] of Object.entries(presets)) {
      const option = page.getByTestId('appearance-accent-' + id)
      await expect(swatchOf(option)).toHaveCSS('background-color', swatch)
      await pickOption(option)
      await expect(root).toHaveAttribute('data-accent', id)
      await navigateShell(page, '/settings/personalization')
      for (const [name, filled] of [['Primary button', primary], ['Sample panel', panel]] as const) {
        await expect(filled).toHaveCSS(
          'background-color',
          id === 'black' && theme === 'dark' ? 'rgb(244, 244, 245)' : swatch,
        )
        const contrast = await filled.evaluate(el => {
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
          const style = getComputedStyle(el)
          const lightness = [luminance(style.color), luminance(style.backgroundColor)]
          return (Math.max(...lightness) + 0.05) / (Math.min(...lightness) + 0.05)
        })
        expect(contrast, name + ' contrast for ' + id).toBeGreaterThanOrEqual(4.5)
      }
      await navigateShell(page, '/settings/workspaces/learn')
    }

    await navigateShell(page, '/home')
    await expect(root).toHaveAttribute('data-accent', 'black')
    await navigateShell(page, '/settings/workspaces/learn')
    await pickOption(page.getByTestId('appearance-accent-lime'))
    await expect(root).toHaveAttribute('data-accent', 'lime')

    await page.reload()
    await expect(root).toHaveAttribute('data-accent', 'lime')
    await expect(page.getByTestId('appearance-accent-lime')).toBeChecked()
    await page.getByTestId('nav-reset-btn').click()
    await expect(page.getByTestId('appearance-accent-indigo')).toBeChecked()
    await expect(root).not.toHaveAttribute('data-accent', /./)
  })
}

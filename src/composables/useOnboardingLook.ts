// The look chosen in onboarding, before a profile (and its settings) exists.
// Every pick shows at once on the document; `persist` writes the picks into the
// new profile's settings, and `discard` puts the document back if the learner
// leaves without making a wallet.
import { ref, watch, type Ref } from 'vue'
import { ACCENT_COLORS, UI_FONT_SCALES, type AccentColor, type UiFontScale } from './useAppearance'
import { useSetting } from './useSettings'

export type LookTheme = 'light' | 'dark' | 'system'

/** The highlight a new wallet starts with. */
export const DEFAULT_ACCENT: AccentColor = 'indigo'

const osDark = () => window.matchMedia?.('(prefers-color-scheme: dark)').matches ?? false

export function useOnboardingLook(): {
  theme: Ref<LookTheme>
  accent: Ref<AccentColor>
  fontScale: Ref<UiFontScale>
  /** Back to the look the step opened with. */
  reset: () => void
  persist: () => Promise<void>
  discard: () => void
} {
  const root = document.documentElement
  const before = { dark: root.classList.contains('dark'), accent: root.dataset.accent, scale: root.dataset.fontScale }
  const theme = ref<LookTheme>(before.dark === osDark() ? 'system' : before.dark ? 'dark' : 'light')
  const accent = ref<AccentColor>(ACCENT_COLORS.find(color => color === before.accent) ?? DEFAULT_ACCENT)
  const fontScale = ref<UiFontScale>(UI_FONT_SCALES.find(scale => scale === before.scale) ?? 'md')

  function mark(name: 'accent' | 'fontScale', value: string, base: string) {
    if (value === base) delete root.dataset[name]
    else root.dataset[name] = value
  }
  watch(theme, value => root.classList.toggle('dark', value === 'dark' || (value === 'system' && osDark())))
  watch(accent, value => mark('accent', value, 'indigo'))
  watch(fontScale, value => mark('fontScale', value, 'md'))

  const opened = { theme: theme.value, accent: accent.value, fontScale: fontScale.value }

  const themeSetting = useSetting<string>('ui.theme')
  const accentSetting = useSetting<string>('ui.accent')
  const scaleSetting = useSetting<string>('ui.font_scale')

  return {
    theme,
    accent,
    fontScale,
    reset() {
      theme.value = opened.theme
      accent.value = opened.accent
      fontScale.value = opened.fontScale
    },
    async persist() {
      await Promise.all([themeSetting.set(theme.value), accentSetting.set(accent.value), scaleSetting.set(fontScale.value)])
    },
    discard() {
      root.classList.toggle('dark', before.dark)
      mark('accent', before.accent ?? 'indigo', 'indigo')
      mark('fontScale', before.scale ?? 'md', 'md')
    },
  }
}

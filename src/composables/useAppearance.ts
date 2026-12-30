import { computed, effectScope, watch } from 'vue'
import { useSetting, useSettings } from './useSettings'

export type UiDensity = 'compact' | 'comfortable' | 'spacious'
export type UiFontScale = 'sm' | 'md' | 'lg' | 'xl'
/** How dark mode separates surfaces: near-black cards on black, or hairlines on black. */
export type DarkDepth = 'pitch' | 'black'

export const ACCENT_COLORS = [
  'indigo',
  'emerald',
  'amber',
  'rose',
  'sky',
  'violet',
  'lime',
  'magenta',
  'electric',
  'orange',
  'black',
] as const

export type AccentColor = (typeof ACCENT_COLORS)[number]

export const UI_DENSITIES: readonly UiDensity[] = ['compact', 'comfortable', 'spacious']
export const UI_FONT_SCALES: readonly UiFontScale[] = ['sm', 'md', 'lg', 'xl']

const accentSetting = useSetting<string>('ui.accent')
const darkDepthSetting = useSetting<string>('ui.dark_depth')
const densitySetting = useSetting<string>('ui.density')
const fontScaleSetting = useSetting<string>('ui.font_scale')
const highContrastSetting = useSetting<boolean>('ui.high_contrast')
const guardianContrastSetting = useSetting<boolean>('guardian.high_contrast')
const reduceTransparencySetting = useSetting<boolean>('ui.reduce_transparency')

function parseAccent(raw: string | null): AccentColor {
  return ACCENT_COLORS.find((color) => color === raw) ?? 'indigo'
}

function parseDarkDepth(raw: string | null): DarkDepth {
  return raw === 'black' ? 'black' : 'pitch'
}

function parseDensity(raw: string | null): UiDensity {
  return UI_DENSITIES.includes(raw as UiDensity) ? (raw as UiDensity) : 'comfortable'
}

function parseFontScale(raw: string | null): UiFontScale {
  return UI_FONT_SCALES.includes(raw as UiFontScale) ? (raw as UiFontScale) : 'md'
}

export function applyAppearanceToDocument() {
  if (typeof document === 'undefined') return
  const root = document.documentElement
  const accent = parseAccent(accentSetting.ref.value)
  const density = parseDensity(densitySetting.ref.value)
  const fontScale = parseFontScale(fontScaleSetting.ref.value)
  const highContrast = Boolean(highContrastSetting.ref.value || guardianContrastSetting.ref.value)
  const reduceTransparency = Boolean(reduceTransparencySetting.ref.value)

  if (accent === 'indigo') delete root.dataset.accent
  else root.dataset.accent = accent

  // Only .dark reads it, so light mode can keep the choice set.
  if (parseDarkDepth(darkDepthSetting.ref.value) === 'black') root.dataset.depth = 'black'
  else delete root.dataset.depth

  if (density === 'comfortable') delete root.dataset.density
  else root.dataset.density = density

  if (fontScale === 'md') delete root.dataset.fontScale
  else root.dataset.fontScale = fontScale

  if (highContrast) root.dataset.contrast = 'high'
  else delete root.dataset.contrast

  if (reduceTransparency) root.dataset.reduceTransparency = 'true'
  else delete root.dataset.reduceTransparency
}

let watcherStarted = false

function ensureWatcher() {
  if (watcherStarted) return
  watcherStarted = true
  // Appearance applies to the whole profile, including routes without the picker.
  effectScope(true).run(() => {
    watch(
      [
        accentSetting.ref,
        darkDepthSetting.ref,
        densitySetting.ref,
        fontScaleSetting.ref,
        highContrastSetting.ref,
        guardianContrastSetting.ref,
        reduceTransparencySetting.ref,
      ],
      () => applyAppearanceToDocument(),
      { immediate: true },
    )
  })
}

export async function initAppearanceFromSettings(): Promise<void> {
  ensureWatcher()
  await useSettings().initialize()
  applyAppearanceToDocument()
}

export function useAppearance() {
  ensureWatcher()

  const accent = computed<AccentColor>({
    get: () => parseAccent(accentSetting.ref.value),
    set: (v) => { void accentSetting.set(v) },
  })

  const darkDepth = computed<DarkDepth>({
    get: () => parseDarkDepth(darkDepthSetting.ref.value),
    set: (v) => { void darkDepthSetting.set(v) },
  })

  const density = computed<UiDensity>({
    get: () => parseDensity(densitySetting.ref.value),
    set: (v) => { void densitySetting.set(v) },
  })

  const fontScale = computed<UiFontScale>({
    get: () => parseFontScale(fontScaleSetting.ref.value),
    set: (v) => { void fontScaleSetting.set(v) },
  })

  const highContrast = computed<boolean>({
    get: () => Boolean(highContrastSetting.ref.value),
    set: (v) => { void highContrastSetting.set(v) },
  })

  const reduceTransparency = computed<boolean>({
    get: () => Boolean(reduceTransparencySetting.ref.value),
    set: (v) => { void reduceTransparencySetting.set(v) },
  })

  async function resetAppearance() {
    await Promise.all([
      accentSetting.reset(),
      darkDepthSetting.reset(),
      densitySetting.reset(),
      fontScaleSetting.reset(),
      highContrastSetting.reset(),
      reduceTransparencySetting.reset(),
    ])
  }

  return {
    accent,
    density,
    fontScale,
    darkDepth,
    highContrast,
    reduceTransparency,
    resetAppearance,
  }
}

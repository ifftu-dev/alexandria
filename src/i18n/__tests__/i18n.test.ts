/**
 * i18n runtime + locale-registry tests.
 *
 * Guards the localization mechanism the whole app depends on: locale
 * resolution, text direction (RTL for Urdu), named interpolation, plurals,
 * and English fallback for missing keys. Uses small inline catalogs so it
 * stays decoupled from the (evolving) real message files — catalog *content*
 * parity is enforced separately by scripts/i18n/check-parity.mjs.
 */
import { describe, expect, it } from 'vitest'
import { createI18n } from 'vue-i18n'

import en from '@/locales/en'
import zh from '@/locales/zh'
import {
  APP_LOCALES,
  LOCALE_META,
  directionOf,
  isAppLocale,
  resolveSupported,
} from '@/locales/meta'

describe('locale registry (meta)', () => {
  it('every launch locale has metadata', () => {
    for (const code of APP_LOCALES) {
      expect(LOCALE_META[code], `meta for ${code}`).toBeTruthy()
      expect(LOCALE_META[code].endonym.length).toBeGreaterThan(0)
    }
  })

  it('Urdu is right-to-left; all others are left-to-right', () => {
    expect(directionOf('ur')).toBe('rtl')
    for (const code of APP_LOCALES) {
      if (code !== 'ur') expect(directionOf(code)).toBe('ltr')
    }
  })

  it('English is the reviewed source locale', () => {
    expect(LOCALE_META.en.reviewed).toBe(true)
  })

  it('resolveSupported maps BCP-47 tags to the nearest supported locale', () => {
    expect(resolveSupported('zh-Hant-TW')).toBe('zh')
    expect(resolveSupported('es-419')).toBe('es')
    expect(resolveSupported('en-US')).toBe('en')
    expect(resolveSupported('pt-BR')).toBe('en') // unsupported → fallback
    expect(resolveSupported(null)).toBe('en')
  })

  it('isAppLocale is a correct type guard', () => {
    expect(isAppLocale('ur')).toBe(true)
    expect(isAppLocale('xx')).toBe(false)
    expect(isAppLocale(42)).toBe(false)
  })
})

describe('untranslated keys fall back to English', () => {
  /**
   * Some surfaces ship English-only for a while — `check-parity.mjs` tracks
   * them in PENDING_TRANSLATION. That is only acceptable because the runtime
   * falls back to English rather than rendering a raw key path at the user.
   *
   * Asserted against the *real* catalogs rather than inline fixtures, because
   * the guarantee that matters is about the strings actually shipped.
   */
  const i18n = createI18n({
    legacy: false,
    locale: 'zh',
    fallbackLocale: 'en',
    messages: { en, zh },
    missingWarn: false,
    fallbackWarn: false,
  })
  const t = i18n.global.t

  it('renders English text, not the key path, for a key missing from a locale', () => {
    const englishTitle = en.profile.talentIndex.title
    expect(englishTitle.length).toBeGreaterThan(0)

    const rendered = t('profile.talentIndex.title')
    expect(rendered).toBe(englishTitle)
    expect(rendered).not.toBe('profile.talentIndex.title')
  })

  it('falls back for interpolated and pluralized keys too', () => {
    // A fallback that dropped interpolation would render the placeholder
    // literally, which is worse than the English sentence.
    expect(t('profile.talentIndex.level', { level: 3 })).toContain('3')
    expect(t('profile.talentIndex.issuers', { count: 2 }, 2)).toContain('2')
  })

  it('still prefers the locale string where one exists', () => {
    // The fallback must not swallow real translations.
    const translated = t('common.actions.cancel')
    expect(translated).toBe(zh.common.actions.cancel)
    expect(translated).not.toBe(en.common.actions.cancel)
  })
})

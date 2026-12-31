import { describe, expect, it } from 'vitest'
import { createI18n } from 'vue-i18n'
import en from '@/locales/en'
import { shortAge, spanLength } from './shortAge'
import type { Composer } from 'vue-i18n'

const t = createI18n({ legacy: false, locale: 'en', messages: { en } }).global.t as unknown as Composer['t']

describe('shortAge', () => {
  const now = 1_800_000_000
  it('uses minutes, hours, yesterday and days before a date', () => {
    expect(shortAge(t, 'en', now - 20, now)).toBe('1m')
    expect(shortAge(t, 'en', now - 3 * 3600, now)).toBe('3h')
    expect(shortAge(t, 'en', now - 30 * 3600, now)).toBe('Yesterday')
    expect(shortAge(t, 'en', now - 4 * 86400, now)).toBe('4d')
    expect(shortAge(t, 'en', now - 30 * 86400, now)).toMatch(/\d/)
  })
  it('says how long is left', () => {
    expect(spanLength(t, 30)).toBe('1 minute')
    expect(spanLength(t, 270)).toBe('5 minutes')
    expect(spanLength(t, 3600)).toBe('1 hour')
    expect(spanLength(t, 5 * 3600)).toBe('5 hours')
    expect(spanLength(t, 30 * 3600)).toBe('1 day')
    expect(spanLength(t, 72 * 3600)).toBe('3 days')
  })
})

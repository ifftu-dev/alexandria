import type { Composer } from 'vue-i18n'

type Translate = Composer['t']

/**
 * A compact age for feeds and threads: "5m", "3h", "Yesterday", "4d", then
 * a short date. `at` and `now` are Unix seconds.
 */
export function shortAge(t: Translate, locale: string, at: number, now = Date.now() / 1000): string {
  const s = Math.max(0, now - at)
  if (s < 3600) return t('common.age.minutes', { n: Math.max(1, Math.round(s / 60)) })
  if (s < 86400) return t('common.age.hours', { n: Math.round(s / 3600) })
  if (s < 172800) return t('common.age.yesterday')
  if (s < 604800) return t('common.age.days', { n: Math.floor(s / 86400) })
  return new Date(at * 1000).toLocaleDateString(locale, { month: 'short', day: 'numeric' })
}

/** "5 minutes", "3 hours", "2 days": how long until a deadline `seconds` away. */
export function spanLength(t: Translate, seconds: number): string {
  if (seconds < 3600) {
    const minutes = Math.max(1, Math.ceil(seconds / 60))
    return t('common.age.spanMinutes', { count: minutes }, minutes)
  }
  const hours = Math.round(seconds / 3600)
  if (hours < 24) return t('common.age.spanHours', { count: hours }, hours)
  const days = Math.round(hours / 24)
  return t('common.age.spanDays', { count: days }, days)
}

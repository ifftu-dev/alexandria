/** "10 minutes ago" in the app's language, for a time in Unix seconds. */
export function timeAgo(seconds: number, locale: string, now = Date.now()): string {
  const minutes = Math.max(0, Math.floor((now / 1000 - seconds) / 60))
  const format = new Intl.RelativeTimeFormat(locale, { numeric: 'auto' })
  if (minutes < 60) return format.format(-minutes, 'minute')
  if (minutes < 1440) return format.format(-Math.floor(minutes / 60), 'hour')
  return format.format(-Math.floor(minutes / 1440), 'day')
}

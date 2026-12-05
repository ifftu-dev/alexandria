import type { StudioConnection } from '@/types'

type Translate = (key: string, values?: Record<string, unknown>) => string

/**
 * Where a draft request goes, in the author's words: the connection's name,
 * whether it is on this device, the author's network or hosted, and the
 * host it reaches. Shown before anything is sent.
 */
export function draftDestination(connection: Pick<StudioConnection, 'name' | 'location' | 'endpoint'>, t: Translate): string {
  let host = connection.endpoint
  try { host = new URL(connection.endpoint).host } catch { /* shown as typed */ }
  const location = t(`instructor.studio.drafts.location.${connection.location}`)
  return t('instructor.studio.drafts.sendsTo', { name: connection.name, location, host })
}

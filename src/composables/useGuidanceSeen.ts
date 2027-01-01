// First-run guides this profile has finished or dismissed on this device:
// the tour of each workspace and the Sentinel introduction. Backed by the
// device-scoped `ui.tour_seen` list, so each guide shows once per profile.

import { computed } from 'vue'
import type { TourWorkspace } from '@/components/layout/tourStops'
import { useSetting } from './useSettings'

export type GuideId = TourWorkspace | 'sentinel'

export function useGuidanceSeen() {
  const setting = useSetting<unknown>('ui.tour_seen')
  /** The seen list, or null until the profile's settings have loaded. */
  const seen = computed<readonly string[] | null>(() => {
    const raw = setting.ref.value
    if (raw === null) return null
    return Array.isArray(raw) ? raw.filter((id): id is string => typeof id === 'string') : []
  })
  function has(id: GuideId): boolean | null {
    return seen.value === null ? null : seen.value.includes(id)
  }
  /** Records a guide as seen. A failed save leaves it available next time. */
  function mark(id: GuideId): void {
    const current = seen.value
    if (current === null || current.includes(id)) return
    void setting.set([...current, id]).catch(() => {})
  }
  return { seen, has, mark }
}

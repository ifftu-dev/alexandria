import { readonly, ref } from 'vue'

import type { CourseTiming } from '@/types'

import { useLocalApi } from './useLocalApi'
import { onProfileLocked } from './useProfiles'

// Course and tutorial lengths with the learner's progress by time, one entry
// per local course (`list_course_timings`). Shared by every card, so pages
// that show cards call `refresh()` when they load; a card on its own calls
// `ensureLoaded()`.

const { invoke } = useLocalApi()

const timings = ref<Record<string, CourseTiming>>({})
let loaded = false
let inFlight: Promise<void> | null = null
let generation = 0

async function refresh(): Promise<void> {
  const started = generation
  const run = invoke<CourseTiming[]>('list_course_timings')
    .then((list) => {
      if (started !== generation || !Array.isArray(list)) return
      timings.value = Object.fromEntries(list.map((item) => [item.course_id, item]))
      loaded = true
    })
    .catch(() => {
      // Lengths are decoration: cards show without them.
    })
  inFlight = run
  await run
  if (inFlight === run) inFlight = null
}

function ensureLoaded(): Promise<void> {
  if (loaded) return Promise.resolve()
  return inFlight ?? refresh()
}

onProfileLocked(() => {
  generation += 1
  timings.value = {}
  loaded = false
  inFlight = null
})

export function useCourseTimings() {
  return {
    timings: readonly(timings),
    timingFor: (courseId: string): CourseTiming | null => timings.value[courseId] ?? null,
    refresh,
    ensureLoaded,
  }
}

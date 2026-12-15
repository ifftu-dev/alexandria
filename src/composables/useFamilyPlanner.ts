import { readonly, ref } from 'vue'
import type { PlannerEdit, PlannerWeek } from '@/types'
import { useLocalApi } from './useLocalApi'
import { getProfileSessionToken } from './profileSession'
import { onProfileLocked } from './useProfiles'

const { invoke } = useLocalApi()
const week = ref<PlannerWeek | null>(null)
const selected = ref('')
const saving = ref(false)
const failed = ref(false)
let generation = 0
let request = 0

async function load(start: string) {
  const current = ++request
  if (start !== selected.value) week.value = null
  selected.value = start
  failed.value = false
  try {
    const data = await invoke<PlannerWeek>('family_planner_week', { start })
    if (current === request) week.value = data
  } catch {
    if (current === request) {
      week.value = null
      failed.value = true
    }
  }
}

async function save(edit: PlannerEdit) {
  if (saving.value) return false
  saving.value = true
  failed.value = false
  const profile = generation
  try {
    await invoke('family_planner_edit', { edit })
    if (profile !== generation) return false
    if (edit.kind === 'plan') {
      const session = getProfileSessionToken()
      void import('./useAutomationEvents')
        .then((m) => {
          if (profile !== generation || !session || session !== getProfileSessionToken()) return
          return m.emitFamilyPlanActivityScheduled({
            title: edit.title,
            scheduledDay: edit.scheduled_day,
          })
        })
        .catch(() => {})
    }
    await load(selected.value)
    return profile === generation
  } catch {
    if (profile === generation) failed.value = true
    return false
  } finally {
    if (profile === generation) saving.value = false
  }
}

onProfileLocked(() => {
  generation++
  request++
  selected.value = ''
  week.value = null
  saving.value = false
  failed.value = false
})

export function useFamilyPlanner() {
  return { week: readonly(week), saving: readonly(saving), failed: readonly(failed), load, save }
}

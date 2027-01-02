import { readonly, shallowRef } from 'vue'
import { onProfileLocked } from '@/composables/useProfiles'

/** The note being written over the current page, and the course it starts in. */
const quickNote = shallowRef<{ courseId: string | null } | null>(null)

onProfileLocked(() => { quickNote.value = null })

export function useQuickNote() {
  return {
    quickNote: readonly(quickNote),
    openQuickNote: (courseId: string | null = null) => { quickNote.value = { courseId } },
    closeQuickNote: () => { quickNote.value = null },
  }
}

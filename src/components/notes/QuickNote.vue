<script setup lang="ts">
// A note written over whatever page is open, without leaving it. It is saved
// to the Inbox unless a course is chosen.
import { ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppModal } from '@/components/ui'
import NoteCapture from './NoteCapture.vue'
import { useKeyboardShortcuts } from '@/composables/useKeyboardShortcuts'
import { anyModalOpen } from '@/composables/useModalFocus'
import { useNotes } from '@/composables/useNotes'
import { useOmniSearch } from '@/composables/useOmniSearch'
import { useQuickNote } from '@/composables/useQuickNote'

const { t } = useI18n()
const notes = useNotes()
const { blocked } = useOmniSearch()
const { quickNote, openQuickNote, closeQuickNote } = useQuickNote()
const courses = ref<{ id: string, title: string }[]>([])

useKeyboardShortcuts().registerAction('quick-note', () => {
  if (!blocked.value && !anyModalOpen()) openQuickNote()
})
watch(blocked, paused => { if (paused) closeQuickNote() })
watch(quickNote, async opened => {
  if (!opened) return
  // Without the list the note can still be saved to the Inbox.
  const overview = await notes.overview().catch(() => null)
  courses.value = overview?.courses.map(course => ({ id: course.course_id, title: course.title })) ?? []
})
</script>

<template>
  <AppModal :open="!!quickNote" :title="t('settings.personalization.shortcutNames.quick-note')" max-width="30rem" phone-sheet @close="closeQuickNote">
    <NoteCapture v-if="quickNote" :courses="courses" :course-id="quickNote.courseId" @saved="closeQuickNote" />
  </AppModal>
</template>

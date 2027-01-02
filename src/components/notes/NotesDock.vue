<script setup lang="ts">
// Notes beside the lesson: a box for a new one, then those already written in
// this lesson and in the rest of the course. The lesson stays in view.
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import NoteCapture, { type CaptureSource } from './NoteCapture.vue'
import { formatNoteTime } from '@/composables/useNotes'
import type { Note } from '@/types'

const props = defineProps<{ source: CaptureSource, notes: readonly Note[], quote: string }>()
const emit = defineEmits<{ close: [], jump: [note: Note], quoted: [] }>()

const { t } = useI18n()
const groups = computed(() => {
  const here = (note: Note) => note.element_id === props.source.elementId
  return [
    { label: t('notes.dock.thisLesson'), here: true, list: props.notes.filter(here) },
    { label: t('notes.dock.otherLessons'), here: false, list: props.notes.filter(note => !here(note)) },
  ].filter(group => group.here || group.list.length)
})
</script>

<template>
  <aside class="dock space-y-4 overflow-y-auto overscroll-contain border-border bg-card p-5 text-sm" data-testid="notes-dock" :aria-label="t('notes.dock.title')" @keydown.esc.stop="emit('close')">
    <div class="flex items-center gap-2">
      <h2 class="me-auto text-base font-semibold text-foreground">{{ t('notes.dock.title') }}</h2>
      <router-link class="px-1 py-2 text-xs font-medium text-primary-text hover:underline" :to="{ name: 'learner-notebook', query: { course: source.courseId } }">
        {{ t('notes.dock.notebook') }}
      </router-link>
      <button type="button" class="grid size-9 place-items-center rounded-lg text-lg text-muted-foreground hover:bg-muted hover:text-foreground" :aria-label="t('notes.dock.close')" @click="emit('close')">×</button>
    </div>
    <NoteCapture :key="source.elementId ?? ''" :source="source" :quote="quote" @close="emit('close')" @quoted="emit('quoted')" />
    <section v-for="group in groups" :key="String(group.here)" class="space-y-2 border-t border-border pt-4">
      <h3 class="text-xs font-semibold text-muted-foreground">{{ group.label }} · {{ group.list.length }}</h3>
      <div v-for="note in group.list" :key="note.id" class="rounded-lg bg-muted/50 p-3">
        <button
          v-if="note.element_id && (note.video_timestamp_seconds !== null || note.anchor_subscreen || !group.here)"
          type="button"
          class="mb-1 block max-w-full truncate text-xs font-medium text-primary-text hover:underline"
          @click="emit('jump', note)"
        >
          {{ note.video_timestamp_seconds !== null ? `▶ ${formatNoteTime(note.video_timestamp_seconds)}` : note.anchor_subscreen ? '§' : '' }}
          {{ group.here ? note.anchor_label : note.element_title }}
        </button>
        <router-link class="block hover:text-primary-text" :to="{ name: 'learner-notebook', query: { note: note.id } }">
          <span class="line-clamp-2 break-words font-semibold" dir="auto">{{ note.heading }}</span>
          <span v-if="note.preview" class="mt-1 line-clamp-2 break-words text-xs text-muted-foreground" dir="auto">{{ note.preview }}</span>
        </router-link>
      </div>
    </section>
  </aside>
</template>

<style scoped>
.dock { flex: none; max-height: 47dvh; border-top-width: 1px; box-shadow: 0 -4px 22px rgb(0 0 0 / 0.07); }
.dock :deep(textarea) { height: 6rem; }
@media (min-width: 1024px) {
  .dock { width: clamp(19.75rem, 27vw, 26.5rem); max-height: none; border-top-width: 0; border-inline-start-width: 1px; box-shadow: none; }
  .dock :deep(textarea) { height: auto; }
}
</style>

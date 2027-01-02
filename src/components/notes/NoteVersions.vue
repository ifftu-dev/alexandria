<script setup lang="ts">
// Two versions of a note, edited apart on two devices, to choose between.
import { onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton } from '@/components/ui'
import { useNotes } from '@/composables/useNotes'
import type { Note, NoteConflictChoice } from '@/types'
import { noteErrorKey } from '@/utils/noteErrors'

/** `note` is the version that was split off. */
const props = defineProps<{ note: Note }>()
const emit = defineEmits<{ settled: [note: Note] }>()

const { t, locale } = useI18n()
const notes = useNotes()
const original = ref<Note | null>(null)
const busy = ref(false)
const error = ref('')

onMounted(async () => {
  if (!props.note.conflict_of) return
  // The other one may be gone by now; this one can then only be kept.
  original.value = await notes.get(props.note.conflict_of).catch(() => null)
})

async function choose(choice: NoteConflictChoice) {
  busy.value = true
  error.value = ''
  try {
    emit('settled', await notes.resolve(props.note.id, choice))
  } catch (e) {
    error.value = t(noteErrorKey(e))
  } finally {
    busy.value = false
  }
}
const when = (note: Note) => new Date(note.updated_at).toLocaleString(locale.value, { dateStyle: 'medium', timeStyle: 'short' })
</script>

<template>
  <div class="space-y-4 text-sm" data-testid="note-versions">
    <p>{{ t('notes.conflict.explain') }}</p>
    <div v-for="version in [original, note].filter(v => v !== null)" :key="version.id" class="space-y-2 rounded-lg bg-muted/70 p-4">
      <p class="flex flex-wrap items-baseline justify-between gap-2"><b class="break-words" dir="auto">{{ version.heading }}</b><span class="text-xs text-muted-foreground">{{ when(version) }}</span></p>
      <p class="max-h-40 overflow-y-auto whitespace-pre-wrap break-words" dir="auto" data-selectable>{{ version.body }}</p>
      <AppButton v-if="original" size="sm" variant="outline" :disabled="busy" @click="choose(version === original ? 'keep_note' : 'keep_other')">{{ t('notes.conflict.useThis') }}</AppButton>
    </div>
    <p v-if="error" role="alert" class="text-error">{{ error }}</p>
    <AppButton :disabled="busy" @click="choose('keep_both')">{{ t('notes.conflict.keepBoth') }}</AppButton>
  </div>
</template>

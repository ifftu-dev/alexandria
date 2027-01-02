<script setup lang="ts">
// Turns something worth remembering into a question to be asked again later.
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, AppTextarea } from '@/components/ui'
import { useLearnerNotebook } from '@/composables/useLearnerNotebook'
import { noteErrorKey } from '@/utils/noteErrors'

const props = defineProps<{
  answer?: string
  noteId?: string
  /** The lesson it is about, when it is not about a note. */
  courseId?: string
  elementId?: string
}>()
const emit = defineEmits<{ saved: [] }>()

const { t } = useI18n()
const notebook = useLearnerNotebook()
const question = ref('')
const answer = ref(props.answer ?? '')
const saving = ref(false)
const error = ref('')

async function save() {
  if (!question.value.trim() || saving.value) return
  saving.value = true
  error.value = ''
  try {
    await notebook.saveQuestion({
      question: question.value.trim(),
      answer: answer.value.trim() || null,
      note_id: props.noteId ?? null,
      course_id: props.courseId ?? null,
      element_id: props.elementId ?? null,
    })
    emit('saved')
  } catch (e) {
    error.value = t(noteErrorKey(e))
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <form class="space-y-4" data-testid="make-question" @submit.prevent="save">
    <AppTextarea v-model="question" :rows="2" :maxlength="1000" required :label="t('notes.recall.question')" :placeholder="t('notes.recall.questionHint')" />
    <AppTextarea v-model="answer" :rows="4" :maxlength="2000" :label="t('notes.recall.answer')" />
    <p class="text-xs text-muted-foreground">{{ t('notes.recall.private') }}</p>
    <p v-if="error" role="alert" class="text-sm text-error">{{ error }}</p>
    <AppButton type="submit" :loading="saving" :disabled="!question.trim()">{{ t('notes.recall.add') }}</AppButton>
  </form>
</template>

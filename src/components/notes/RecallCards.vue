<script setup lang="ts">
// The questions due now, one at a time: answer from memory, then check.
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, EmptyState } from '@/components/ui'
import { useLearnerNotebook } from '@/composables/useLearnerNotebook'
import type { RecallRating, SavedRecallQuestion } from '@/types'
import { vFormulaText } from '@/utils/formulas'
import { noteErrorKey } from '@/utils/noteErrors'

const emit = defineEmits<{ done: [], reviewed: [] }>()

const { t, locale } = useI18n()
const notebook = useLearnerNotebook()
const due = ref<SavedRecallQuestion[] | null>(null)
const next = ref<string | null>(null)
const index = ref(0)
const shown = ref(false)
const busy = ref(false)
const error = ref('')
const card = computed(() => due.value?.[index.value])

onMounted(async () => {
  try {
    const all = await notebook.questions()
    const now = Date.now()
    due.value = all.filter(q => Date.parse(q.due_at) <= now)
    next.value = all.map(q => q.due_at).filter(at => Date.parse(at) > now).sort()[0] ?? null
  } catch (e) {
    error.value = t(noteErrorKey(e))
  }
})

const when = (at: string) => new Date(at).toLocaleString(locale.value, { dateStyle: 'medium', timeStyle: 'short' })

async function rate(rating: RecallRating) {
  if (!card.value || busy.value) return
  busy.value = true
  error.value = ''
  try {
    await notebook.reviewQuestion(card.value.id, rating)
    index.value++
    shown.value = false
    emit('reviewed')
  } catch (e) {
    error.value = t(noteErrorKey(e))
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div class="space-y-4" data-testid="recall-cards">
    <p v-if="error" role="alert" class="text-sm text-error">{{ error }}</p>
    <template v-if="card && due">
      <p class="text-sm text-muted-foreground">{{ t('notes.recall.position', { current: index + 1, total: due.length }) }}</p>
      <h3 class="break-words text-lg font-semibold text-foreground" dir="auto" v-formula-text="card.question_text" />
      <router-link
        v-if="card.note_id || (card.course_id && card.element_id)"
        class="block truncate text-xs font-medium text-primary-text hover:underline"
        :to="card.note_id
          ? { name: 'learner-notebook', query: { note: card.note_id } }
          : { name: 'learn', params: { id: card.course_id }, query: { element: card.element_id } }"
        @click="emit('done')"
      >{{ card.lesson_title || t('notes.recall.openNote') }}</router-link>
      <template v-if="shown || !card.answer">
        <p v-if="card.answer" class="whitespace-pre-wrap break-words rounded-lg bg-muted p-4 text-sm" dir="auto" data-testid="recall-answer" v-formula-text="card.answer" />
        <p v-else class="text-sm text-muted-foreground">{{ t('notes.recall.aloud') }}</p>
        <div class="flex flex-wrap gap-2">
          <AppButton variant="outline" :disabled="busy" @click="rate('again')">{{ t('notes.recall.again') }}</AppButton>
          <AppButton :disabled="busy" @click="rate('got_it')">{{ t('notes.recall.gotIt') }}</AppButton>
          <AppButton variant="ghost" :disabled="busy" @click="rate('retire')">{{ t('notes.recall.retire') }}</AppButton>
        </div>
      </template>
      <AppButton v-else @click="shown = true">{{ t('notes.recall.showAnswer') }}</AppButton>
    </template>
    <EmptyState
      v-else-if="due"
      compact
      illustration="award"
      :title="due.length ? t('notes.recall.complete') : t('notes.recall.nothingDue')"
      :description="next ? t('notes.recall.next', { when: when(next) }) : t('notes.recall.how')"
    >
      <template #action><AppButton @click="emit('done')">{{ t('notes.recall.done') }}</AppButton></template>
    </EmptyState>
  </div>
</template>

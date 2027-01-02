<script setup lang="ts">
// Planning study time, what to revise next, and how it has gone.
import { onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import LearnerPlanner from '@/components/guardian/LearnerPlanner.vue'
import { useLearnerNotebook } from '@/composables/useLearnerNotebook'
import { useLearningInsights } from '@/composables/useLearningInsights'
import type { RecallRating, SavedRecallQuestion } from '@/types'
import { noteErrorKey } from '@/utils/noteErrors'
import LearningAnalyticsPanel from './LearningAnalyticsPanel.vue'
import RevisionDeckPanel from './RevisionDeckPanel.vue'
import StudyPlannerPanel from './StudyPlannerPanel.vue'

/** Whether an adult helps plan, as for a child. */
defineProps<{ guarded: boolean }>()
const emit = defineEmits<{ reviewed: [] }>()

const { t } = useI18n()
const notebook = useLearnerNotebook()
const insights = useLearningInsights()
const questions = ref<SavedRecallQuestion[]>([])
const busy = ref(false)
const error = ref('')

async function load() {
  try {
    questions.value = await notebook.questions()
    error.value = ''
  } catch (e) {
    error.value = t(noteErrorKey(e))
  }
}
onMounted(() => {
  void load()
  void insights.refresh()
})

async function review(id: string, rating: RecallRating) {
  if (busy.value) return
  busy.value = true
  try {
    await notebook.reviewQuestion(id, rating)
    await load()
    emit('reviewed')
  } catch (e) {
    error.value = t(noteErrorKey(e))
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div class="mx-auto w-full max-w-4xl space-y-6" data-testid="study-plan-view">
    <p v-if="error" role="alert" class="text-sm text-error">{{ error }}</p>
    <StudyPlannerPanel
      :snapshots="insights.snapshots.value"
      :loading="insights.loading.value"
      :error="insights.error.value"
      @retry="insights.refresh()"
    />
    <RevisionDeckPanel
      :questions="questions"
      :snapshots="insights.snapshots.value"
      :busy="busy"
      :error="insights.error.value"
      @review-recall="review"
      @retry="insights.refresh()"
    />
    <LearningAnalyticsPanel
      :snapshots="insights.snapshots.value"
      :recall-count="questions.length"
      :loading="insights.loading.value"
      :error="insights.error.value"
      @retry="insights.refresh()"
    />
    <LearnerPlanner v-if="guarded" />
  </div>
</template>

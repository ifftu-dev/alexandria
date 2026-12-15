<script setup lang="ts">
import LearnerPlanner from '@/components/guardian/LearnerPlanner.vue'
import StudyPlannerPanel from '@/components/learn/StudyPlannerPanel.vue'
import RevisionDeckPanel from '@/components/learn/RevisionDeckPanel.vue'
import LearningAnalyticsPanel from '@/components/learn/LearningAnalyticsPanel.vue'
import { computed, onMounted, ref } from 'vue'
import { useRoute } from 'vue-router'
import NotebookTransparency from '@/components/guardian/NotebookTransparency.vue'
import NotebookShare from '@/components/guardian/NotebookShare.vue'
import { AppButton } from '@/components/ui'
import { useLearnerNotebook } from '@/composables/useLearnerNotebook'
import { useLearningInsights } from '@/composables/useLearningInsights'
import type { SavedRecallQuestion } from '@/types'

const route = useRoute()
const notebook = useLearnerNotebook()
const insights = useLearningInsights()
const questions = ref<SavedRecallQuestion[]>([])
const draft = ref('')
const busy = ref(false)
const error = ref('')
const course = computed(() => typeof route.query.course === 'string' ? route.query.course : '')
const element = computed(() => typeof route.query.element === 'string' ? route.query.element : '')

async function refresh(action?: () => Promise<void>) {
  if (busy.value) return
  busy.value = true
  error.value = ''
  try {
    await action?.()
    questions.value = await notebook.questions()
  } catch (e) {
    error.value = String(e)
  } finally {
    busy.value = false
  }
}

async function save() {
  await refresh(async () => {
    await notebook.saveQuestion(course.value, element.value, draft.value)
    draft.value = ''
  })
}
async function reviewRecall(id: string, retire: boolean) {
  await refresh(() => notebook.reviewQuestion(id, retire))
}

onMounted(() => {
  void refresh()
  void insights.refresh()
})
</script>

<template>
  <main class="mx-auto max-w-3xl space-y-6 p-4">
    <h1 class="text-2xl font-bold">{{ $t('learn.notebook.title') }}</h1>
    <section class="space-y-3 rounded-xl border border-border p-4">
      <h2 class="text-lg font-semibold">{{ $t('learn.notebook.recall') }}</h2>
      <p>{{ $t('learn.notebook.local') }}</p>
      <form v-if="course && element" class="space-y-2" @submit.prevent="save">
        <label class="block">{{ $t('learn.notebook.question') }}
          <textarea v-model="draft" maxlength="1000" required class="input block w-full" />
        </label>
        <AppButton type="submit" :disabled="busy || !draft.trim()">{{ $t('common.actions.save') }}</AppButton>
      </form>
      <p v-if="!questions.length && !busy">{{ $t('learn.notebook.emptyRecall') }}</p>
      <p v-if="questions.length">{{ $t('learn.notebook.recallAloud') }}</p>
      <article v-for="q in questions" :key="q.id" class="space-y-2 border-t border-border py-3">
        <p class="break-words font-medium">{{ q.question_text }}</p>
        <router-link v-if="q.course_id && q.element_id" class="text-primary underline"
          :to="{ name: 'learn', params: { id: q.course_id }, query: { element: q.element_id } }">{{ q.lesson_title }}</router-link>
        <div class="flex flex-wrap gap-2">
          <AppButton variant="outline" :disabled="busy" @click="refresh(() => notebook.reviewQuestion(q.id, false))">{{ $t('learn.notebook.keep') }}</AppButton>
          <AppButton variant="outline" :disabled="busy" @click="refresh(() => notebook.reviewQuestion(q.id, true))">{{ $t('learn.notebook.retire') }}</AppButton>
        </div>
      </article>
      <p v-if="error" role="alert">{{ error }}</p>
    </section>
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
      @review-recall="reviewRecall"
      @retry="insights.refresh()"
    />
    <LearningAnalyticsPanel
      :snapshots="insights.snapshots.value"
      :recall-count="questions.length"
      :loading="insights.loading.value"
      :error="insights.error.value"
      @retry="insights.refresh()"
    />
    <NotebookShare :lesson-id="element" />
    <NotebookTransparency />
    <LearnerPlanner />
  </main>
</template>

<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton } from '@/components/ui'
import AppSwitch from '@/components/ui/AppSwitch.vue'
import {
  REVISION_CADENCES,
  REVISION_DAILY_LIMITS,
} from '@/composables/learningPersonalizationRegistry'
import { useLearningPersonalization } from '@/composables/useLearningPersonalization'
import { buildRevisionQueue, type CourseStudySnapshot } from '@/composables/useLearningInsights'
import type { RecallRating, SavedRecallQuestion } from '@/types'

const props = defineProps<{
  preferencesOnly?: boolean
  questions: readonly SavedRecallQuestion[]
  snapshots: readonly CourseStudySnapshot[]
  busy?: boolean
  error?: string | null
}>()

const emit = defineEmits<{
  (e: 'review-recall', id: string, rating: RecallRating): void
  (e: 'retry'): void
}>()

const { t } = useI18n()
const prefs = useLearningPersonalization()
const promptDismissed = ref(false)
const RATINGS = { again: 'notes.recall.again', got_it: 'notes.recall.gotIt', retire: 'notes.recall.retire' } as const

const queue = computed(() =>
  buildRevisionQueue(
    props.questions,
    props.snapshots,
    prefs.revisionCadence.value,
    prefs.revisionDailyLimit.value,
  ),
)

const answers = computed(() => new Map(props.questions.map(q => [q.id as string | null, q.answer])))
const nextPromptItem = computed(() => queue.value[0] ?? null)
const showInAppPrompt = computed(() =>
  prefs.revisionAutoPrompt.value && !promptDismissed.value && queue.value.length > 0,
)
</script>

<template>
  <section class="card space-y-5 p-4 sm:p-5" data-revision-deck>
    <div class="flex flex-wrap items-start justify-between gap-2">
      <div>
        <h2 class="text-lg font-semibold text-foreground">{{ t('learn.revision.title') }}</h2>
        <p class="text-xs text-muted-foreground">{{ t('learn.revision.subtitle') }}</p>
      </div>
      <AppButton
        variant="ghost"
        size="sm"
        data-reset-revision
        :disabled="prefs.settingsUnavailable.value || !prefs.isRevisionModified.value"
        @click="prefs.resetRevision()"
      >
        {{ t('learn.personalization.resetDefaults') }}
      </AppButton>
    </div>

    <p
      v-if="prefs.settingsUnavailable.value"
      data-settings-unavailable
      role="status"
      class="rounded-lg border border-border bg-muted/30 px-3 py-2 text-xs text-muted-foreground"
    >
      {{ t('learn.personalization.settingsUnavailable') }}
    </p>
    <div
      v-if="prefs.writeError.value"
      data-settings-write-error
      role="alert"
      class="flex items-center justify-between gap-2 rounded-lg border border-destructive/40 bg-destructive/10 px-3 py-2 text-xs text-destructive"
    >
      <span>{{ t('learn.personalization.saveFailed') }}</span>
      <AppButton variant="ghost" size="sm" @click="prefs.clearWriteError()">
        {{ t('learn.package.dismiss') }}
      </AppButton>
    </div>

    <!-- Revision preferences -->
    <div class="grid grid-cols-1 gap-4 md:grid-cols-2">
      <fieldset class="space-y-2">
        <legend class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
          {{ t('learn.revision.cadenceLabel') }}
        </legend>
        <div class="grid grid-cols-3 gap-1.5">
          <button
            v-for="cadence in REVISION_CADENCES"
            :key="cadence"
            type="button"
            :aria-pressed="prefs.revisionCadence.value === cadence"
            class="pressable min-h-9 rounded-lg border [overflow-wrap:anywhere] px-2.5 py-1.5 text-xs font-medium transition-colors duration-(--duration-fast)"
            :class="prefs.revisionCadence.value === cadence
              ? 'border-primary bg-primary/10 text-primary-text'
              : 'border-border bg-card text-foreground hover:bg-muted/40'"
            @click="prefs.setRevisionCadence(cadence)"
          >
            {{ t(`learn.revision.cadences.${cadence}`) }}
          </button>
        </div>
      </fieldset>

      <fieldset class="space-y-2">
        <legend class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
          {{ t('learn.revision.limitLabel') }}
        </legend>
        <div class="grid grid-cols-4 gap-1.5">
          <button
            v-for="limit in REVISION_DAILY_LIMITS"
            :key="limit"
            type="button"
            :aria-pressed="prefs.revisionDailyLimit.value === limit"
            class="pressable min-h-9 rounded-lg border [overflow-wrap:anywhere] px-2 py-1.5 text-xs font-medium tabular-nums transition-colors duration-(--duration-fast)"
            :class="prefs.revisionDailyLimit.value === limit
              ? 'border-primary bg-primary/10 text-primary-text'
              : 'border-border bg-card text-foreground hover:bg-muted/40'"
            @click="prefs.setRevisionDailyLimit(limit)"
          >
            {{ limit }}
          </button>
        </div>
      </fieldset>
    </div>

    <div class="flex items-center justify-between gap-4 rounded-lg border border-border bg-card/60 p-3">
      <div class="min-w-0">
        <p class="text-sm font-medium text-foreground">{{ t('learn.revision.autoPromptLabel') }}</p>
        <p class="text-xs text-muted-foreground">{{ t('learn.revision.autoPromptDesc') }}</p>
      </div>
      <AppSwitch
        :model-value="prefs.revisionAutoPrompt.value"
        :label="t('learn.revision.autoPromptLabel')"
        @update:model-value="prefs.setRevisionAutoPrompt"
      />
    </div>

    <template v-if="!preferencesOnly">
      <!-- In-app due-revision prompt banner (governed by revisionAutoPrompt) -->
      <div
        v-if="showInAppPrompt"
        data-revision-prompt
        role="status"
        class="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-primary/30 bg-primary/10 p-3"
      >
        <div class="min-w-0 flex-1">
          <p class="text-xs font-semibold text-primary">
            {{ t('learn.revision.promptBannerTitle', { count: queue.length }) }}
          </p>
          <p v-if="nextPromptItem" class="truncate text-xs text-foreground">
            {{ nextPromptItem.title }}
          </p>
        </div>
        <div class="flex items-center gap-2">
          <router-link
            v-if="nextPromptItem?.courseId && nextPromptItem?.elementId"
            class="pressable inline-flex items-center rounded-lg bg-primary px-2.5 py-1.5 text-xs font-medium text-primary-foreground"
            :to="{ name: 'learn', params: { id: nextPromptItem.courseId }, query: { element: nextPromptItem.elementId } }"
          >
            {{ t('learn.revision.openLesson') }}
          </router-link>
          <AppButton variant="ghost" size="sm" @click="promptDismissed = true">
            {{ t('learn.package.dismiss') }}
          </AppButton>
        </div>
      </div>

      <div v-if="error" data-revision-error role="alert" class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-destructive/40 bg-destructive/10 p-3 text-xs text-destructive">
        <span>{{ t('learn.revision.loadFailed') }}</span>
        <AppButton variant="outline" size="sm" @click="emit('retry')">
          {{ t('common.actions.retry') }}
        </AppButton>
      </div>

      <!-- Manual revision queue (always usable regardless of auto-prompt setting) -->
      <div v-if="queue.length === 0" class="rounded-lg border border-dashed border-border p-4 text-sm text-muted-foreground">
        {{ t('learn.revision.emptyQueue') }}
      </div>

      <div v-else data-revision-manual-queue class="space-y-2.5">
        <p class="text-xs font-medium text-muted-foreground">
          {{ t('learn.revision.queueCount', { count: queue.length, limit: prefs.revisionDailyLimit.value }) }}
        </p>
        <ul class="space-y-2.5">
          <li
            v-for="item in queue"
            :key="item.id"
            class="space-y-2 rounded-lg border border-border bg-card/60 p-3"
          >
            <div class="flex flex-wrap items-start justify-between gap-2">
              <div class="min-w-0 flex-1">
                <p class="break-words text-sm font-medium text-foreground">{{ item.title }}</p>
                <p class="truncate text-xs text-muted-foreground">{{ item.subtitle }}</p>
                <details v-if="answers.get(item.recallQuestionId)" class="mt-1 text-xs text-foreground">
                  <summary class="cursor-pointer text-primary-text">{{ t('notes.recall.showAnswer') }}</summary>
                  <p class="mt-1 whitespace-pre-wrap break-words">{{ answers.get(item.recallQuestionId) }}</p>
                </details>
              </div>
              <span
                class="shrink-0 rounded-full px-2 py-0.5 text-[11px] font-medium"
                :class="item.reason === 'low_score'
                  ? 'bg-amber-500/15 text-amber-600 dark:text-amber-400'
                  : 'bg-primary/10 text-primary-text'"
              >
                {{ item.reason === 'low_score' && item.scorePercent !== null
                  ? t('learn.revision.reasonLowScore', { score: item.scorePercent })
                  : item.reason === 'recall'
                    ? t('learn.revision.reasonRecall')
                    : t('learn.revision.reasonSpaced') }}
              </span>
            </div>

            <div class="flex flex-wrap items-center gap-2">
              <router-link
                v-if="item.courseId && item.elementId"
                class="pressable inline-flex items-center rounded-lg bg-primary/10 px-2.5 py-1.5 text-xs font-medium text-primary-text hover:bg-primary/20"
                :to="{ name: 'learn', params: { id: item.courseId }, query: { element: item.elementId } }"
              >
                {{ t('learn.revision.openLesson') }}
              </router-link>
              <template v-if="item.recallQuestionId">
                <AppButton
                  v-for="(label, rating) in RATINGS"
                  :key="rating"
                  variant="outline"
                  size="sm"
                  :disabled="busy"
                  @click="emit('review-recall', item.recallQuestionId, rating)"
                >
                  {{ t(label) }}
                </AppButton>
              </template>
            </div>
          </li>
        </ul>
      </div>
    </template>
  </section>
</template>

<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppBadge, AppButton } from '@/components/ui'
import type { IrlCompletionRule, IrlReviewConfig, PreviewReceipt } from '@/types'
import {
  createDefaultIrlRubricCriterion,
  validateIrlReviewConfig,
} from '@/utils/irlReviewConfig'

const props = defineProps<{
  modelValue: IrlReviewConfig
  receipt: PreviewReceipt | null
  checkingReceipt?: boolean
}>()

const emit = defineEmits<{
  'update:modelValue': [IrlReviewConfig]
  'open-preview': []
}>()

const { t } = useI18n()

const validationErrors = computed(() => validateIrlReviewConfig(props.modelValue))
const canPreview = computed(() => validationErrors.value.length === 0)

function update(patch: Partial<IrlReviewConfig>) {
  emit('update:modelValue', {
    ...props.modelValue,
    ...patch,
  })
}

const maxSizeMb = computed({
  get: () => Math.max(1, Math.round(props.modelValue.max_file_bytes / (1024 * 1024))),
  set: (value: number) => {
    const mb = Number.isFinite(value) && value >= 1 ? Math.min(20, Math.round(value)) : 1
    update({ max_file_bytes: mb * 1024 * 1024 })
  },
})

const passScorePct = computed({
  get: () => Math.round(props.modelValue.pass_score * 100),
  set: (value: number) => {
    const pct = Number.isFinite(value) ? Math.min(100, Math.max(0, Math.round(value))) : 60
    update({ pass_score: pct / 100 })
  },
})

const maxAttemptsText = computed({
  get: () => (props.modelValue.max_attempts == null ? '' : String(props.modelValue.max_attempts)),
  set: (value: string | number) => {
    const trimmed = String(value ?? '').trim()
    if (!trimmed) {
      update({ max_attempts: null })
      return
    }
    const parsed = Number.parseInt(trimmed, 10)
    update({ max_attempts: Number.isInteger(parsed) && parsed >= 1 ? parsed : null })
  },
})

const skillsCsv = computed({
  get: () => props.modelValue.default_skills.join(', '),
  set: (value: string) => {
    const list = value
      .split(',')
      .map(s => s.trim())
      .filter(Boolean)
    update({ default_skills: list })
  },
})

function onCompletionRuleChange(event: Event) {
  const value = (event.target as HTMLSelectElement).value as IrlCompletionRule
  update({ completion_rule: value })
}

function addCriterion() {
  const nextIndex = props.modelValue.rubric.length + 1
  const next = createDefaultIrlRubricCriterion(nextIndex)
  next.id = `criterion-${Date.now().toString(36)}-${nextIndex}`
  next.levels = next.levels.map((lvl, idx) => ({ ...lvl, id: `${next.id}-level-${idx + 1}` }))
  update({ rubric: [...props.modelValue.rubric, next] })
}

function removeCriterion(index: number) {
  const rubric = props.modelValue.rubric.filter((_, idx) => idx !== index)
  update({ rubric })
}

function updateCriterion(index: number, patch: Partial<IrlReviewConfig['rubric'][number]>) {
  const rubric = props.modelValue.rubric.map((item, idx) =>
    idx === index ? { ...item, ...patch } : item,
  )
  update({ rubric })
}

function addLevel(criterionIndex: number) {
  const criterion = props.modelValue.rubric[criterionIndex]
  if (!criterion) return
  const nextIdx = criterion.levels.length + 1
  const levels = [
    ...criterion.levels,
    {
      id: `${criterion.id}-level-${Date.now().toString(36)}-${nextIdx}`,
      label: '',
      description: '',
      score: 0.5,
    },
  ]
  updateCriterion(criterionIndex, { levels })
}

function removeLevel(criterionIndex: number, levelIndex: number) {
  const criterion = props.modelValue.rubric[criterionIndex]
  if (!criterion || criterion.levels.length <= 1) return
  const levels = criterion.levels.filter((_, idx) => idx !== levelIndex)
  updateCriterion(criterionIndex, { levels })
}

function updateLevel(
  criterionIndex: number,
  levelIndex: number,
  patch: Partial<IrlReviewConfig['rubric'][number]['levels'][number]>,
) {
  const criterion = props.modelValue.rubric[criterionIndex]
  if (!criterion) return
  const levels = criterion.levels.map((lvl, idx) => (idx === levelIndex ? { ...lvl, ...patch } : lvl))
  updateCriterion(criterionIndex, { levels })
}

const previewStatusText = computed(() => {
  if (props.checkingReceipt) return t('instructor.editors.irlReview.preview.checking')
  if (props.receipt?.verified) return t('instructor.editors.irlReview.preview.verified')
  if (props.receipt?.learner_previewed_at) {
    return t('instructor.editors.irlReview.preview.needsReviewer')
  }
  return t('instructor.editors.irlReview.preview.unverified')
})
</script>

<template>
  <div class="space-y-5">
    <!-- Prompt -->
    <div>
      <label class="mb-1 block text-xs font-medium text-muted-foreground">
        {{ $t('instructor.editors.irlReview.promptLabel') }}
      </label>
      <textarea
        data-testid="irl-prompt-input"
        :value="modelValue.prompt"
        rows="4"
        class="w-full rounded-md border border-border bg-background p-3 text-sm text-foreground"
        :placeholder="$t('instructor.editors.irlReview.promptPlaceholder')"
        @input="update({ prompt: ($event.target as HTMLTextAreaElement).value })"
      />
    </div>

    <!-- Accepted formats & limits -->
    <div class="grid grid-cols-1 gap-3 sm:grid-cols-3">
      <div class="sm:col-span-1">
        <label class="mb-1 block text-xs font-medium text-muted-foreground">
          {{ $t('instructor.editors.irlReview.acceptLabel') }}
        </label>
        <input
          data-testid="irl-accept-input"
          type="text"
          :value="modelValue.accept"
          class="w-full rounded-md border border-border bg-background px-3 py-2 text-sm text-foreground"
          :placeholder="$t('instructor.editors.irlReview.acceptPlaceholder')"
          @input="update({ accept: ($event.target as HTMLInputElement).value })"
        >
      </div>
      <div>
        <label class="mb-1 block text-xs font-medium text-muted-foreground">
          {{ $t('instructor.editors.irlReview.maxSizeMbLabel') }}
        </label>
        <input
          data-testid="irl-max-size-mb"
          v-model.number="maxSizeMb"
          type="number"
          min="1"
          max="20"
          class="w-full rounded-md border border-border bg-background px-3 py-2 text-sm text-foreground"
        >
      </div>
      <div>
        <label class="mb-1 block text-xs font-medium text-muted-foreground">
          {{ $t('instructor.editors.irlReview.maxFilesLabel') }}
        </label>
        <input
          data-testid="irl-max-files"
          type="number"
          min="1"
          max="20"
          :value="modelValue.max_files"
          class="w-full rounded-md border border-border bg-background px-3 py-2 text-sm text-foreground"
          @input="update({ max_files: Math.max(1, Number(($event.target as HTMLInputElement).value) || 1) })"
        >
      </div>
    </div>

    <!-- Completion rule & pass score -->
    <div class="grid grid-cols-1 gap-3 sm:grid-cols-2">
      <div>
        <label class="mb-1 block text-xs font-medium text-muted-foreground">
          {{ $t('instructor.editors.irlReview.completionRuleLabel') }}
        </label>
        <select
          data-testid="irl-completion-rule"
          :value="modelValue.completion_rule"
          class="w-full rounded-md border border-border bg-background px-3 py-2 text-sm text-foreground"
          @change="onCompletionRuleChange"
        >
          <option value="released_passing">
            {{ $t('instructor.editors.irlReview.completionRules.releasedPassing') }}
          </option>
          <option value="submission">
            {{ $t('instructor.editors.irlReview.completionRules.submission') }}
          </option>
        </select>
      </div>
      <div v-if="modelValue.completion_rule === 'released_passing'">
        <label class="mb-1 block text-xs font-medium text-muted-foreground">
          {{ $t('instructor.editors.irlReview.passScoreLabel') }}
        </label>
        <input
          data-testid="irl-pass-score"
          v-model.number="passScorePct"
          type="number"
          min="0"
          max="100"
          class="w-full rounded-md border border-border bg-background px-3 py-2 text-sm text-foreground"
        >
      </div>
    </div>

    <!-- Optional schedule & attempt limits -->
    <div class="grid grid-cols-1 gap-3 sm:grid-cols-3">
      <div>
        <label class="mb-1 block text-xs font-medium text-muted-foreground">
          {{ $t('instructor.editors.irlReview.dueAtLabel') }}
        </label>
        <input
          data-testid="irl-due-at"
          type="text"
          :value="modelValue.due_at ?? ''"
          class="w-full rounded-md border border-border bg-background px-3 py-2 text-sm text-foreground"
          :placeholder="$t('instructor.editors.irlReview.timestampPlaceholder')"
          @input="update({ due_at: ($event.target as HTMLInputElement).value.trim() || null })"
        >
      </div>
      <div>
        <label class="mb-1 block text-xs font-medium text-muted-foreground">
          {{ $t('instructor.editors.irlReview.cutoffAtLabel') }}
        </label>
        <input
          data-testid="irl-cutoff-at"
          type="text"
          :value="modelValue.cutoff_at ?? ''"
          class="w-full rounded-md border border-border bg-background px-3 py-2 text-sm text-foreground"
          :placeholder="$t('instructor.editors.irlReview.timestampPlaceholder')"
          @input="update({ cutoff_at: ($event.target as HTMLInputElement).value.trim() || null })"
        >
      </div>
      <div>
        <label class="mb-1 block text-xs font-medium text-muted-foreground">
          {{ $t('instructor.editors.irlReview.maxAttemptsLabel') }}
        </label>
        <input
          data-testid="irl-max-attempts"
          v-model="maxAttemptsText"
          type="number"
          min="1"
          class="w-full rounded-md border border-border bg-background px-3 py-2 text-sm text-foreground"
          :placeholder="$t('instructor.editors.irlReview.unlimitedPlaceholder')"
        >
      </div>
    </div>

    <!-- Rubric criteria -->
    <div class="space-y-3 rounded-lg border border-border bg-card p-3">
      <div class="flex items-center justify-between gap-2">
        <div>
          <h4 class="text-xs font-semibold text-foreground">
            {{ $t('instructor.editors.irlReview.rubricHeading') }}
          </h4>
          <p class="text-xs text-muted-foreground">
            {{ $t('instructor.editors.irlReview.rubricHelp') }}
          </p>
        </div>
        <AppButton
          type="button"
          size="xs"
          variant="outline"
          data-testid="irl-add-criterion"
          @click="addCriterion"
        >
          {{ $t('instructor.editors.irlReview.addCriterion') }}
        </AppButton>
      </div>

      <div
        v-for="(criterion, cIdx) in modelValue.rubric"
        :key="criterion.id"
        class="space-y-3 rounded-md border border-border bg-background p-3"
      >
        <div class="grid grid-cols-1 gap-2 sm:grid-cols-4">
          <div class="sm:col-span-2">
            <label class="mb-1 block text-xs text-muted-foreground">
              {{ $t('instructor.editors.irlReview.criterionTitleLabel') }}
            </label>
            <input
              :data-testid="`irl-criterion-title-${cIdx}`"
              type="text"
              :value="criterion.title"
              class="w-full rounded-md border border-border bg-background px-2.5 py-1.5 text-sm text-foreground"
              :placeholder="$t('instructor.editors.irlReview.criterionTitlePlaceholder')"
              @input="updateCriterion(cIdx, { title: ($event.target as HTMLInputElement).value })"
            >
          </div>
          <div>
            <label class="mb-1 block text-xs text-muted-foreground">
              {{ $t('instructor.editors.irlReview.criterionWeightLabel') }}
            </label>
            <input
              type="number"
              min="0.1"
              step="0.5"
              :value="criterion.weight"
              class="w-full rounded-md border border-border bg-background px-2.5 py-1.5 text-sm text-foreground"
              @input="updateCriterion(cIdx, { weight: Number(($event.target as HTMLInputElement).value) || 1 })"
            >
          </div>
          <div class="flex items-end justify-end">
            <AppButton
              type="button"
              size="xs"
              variant="ghost"
              @click="removeCriterion(cIdx)"
            >
              {{ $t('instructor.editors.irlReview.removeCriterion') }}
            </AppButton>
          </div>
        </div>

        <div>
          <label class="mb-1 block text-xs text-muted-foreground">
            {{ $t('instructor.editors.irlReview.criterionDescriptionLabel') }}
          </label>
          <input
            type="text"
            :value="criterion.description"
            class="w-full rounded-md border border-border bg-background px-2.5 py-1.5 text-xs text-foreground"
            :placeholder="$t('instructor.editors.irlReview.criterionDescriptionPlaceholder')"
            @input="updateCriterion(cIdx, { description: ($event.target as HTMLInputElement).value })"
          >
        </div>

        <!-- Levels -->
        <div class="space-y-2 border-t border-border/60 pt-2">
          <div class="flex items-center justify-between">
            <span class="text-xs font-medium text-muted-foreground">
              {{ $t('instructor.editors.irlReview.levelsHeading') }}
            </span>
            <AppButton type="button" size="xs" variant="ghost" @click="addLevel(cIdx)">
              {{ $t('instructor.editors.irlReview.addLevel') }}
            </AppButton>
          </div>
          <div
            v-for="(level, lIdx) in criterion.levels"
            :key="level.id"
            class="grid grid-cols-1 gap-2 sm:grid-cols-12 items-center"
          >
            <input
              type="text"
              :value="level.label"
              class="sm:col-span-3 rounded-md border border-border bg-background px-2 py-1 text-xs text-foreground"
              :placeholder="$t('instructor.editors.irlReview.levelLabelPlaceholder')"
              @input="updateLevel(cIdx, lIdx, { label: ($event.target as HTMLInputElement).value })"
            >
            <input
              type="text"
              :value="level.description"
              class="sm:col-span-6 rounded-md border border-border bg-background px-2 py-1 text-xs text-foreground"
              :placeholder="$t('instructor.editors.irlReview.levelDescriptionPlaceholder')"
              @input="updateLevel(cIdx, lIdx, { description: ($event.target as HTMLInputElement).value })"
            >
            <input
              type="number"
              min="0"
              max="100"
              :value="Math.round(level.score * 100)"
              class="sm:col-span-2 rounded-md border border-border bg-background px-2 py-1 text-xs text-foreground"
              :aria-label="$t('instructor.editors.irlReview.levelScorePctLabel')"
              @input="updateLevel(cIdx, lIdx, { score: Math.min(1, Math.max(0, (Number(($event.target as HTMLInputElement).value) || 0) / 100)) })"
            >
            <AppButton
              v-if="criterion.levels.length > 1"
              type="button"
              size="xs"
              variant="ghost"
              class="sm:col-span-1"
              @click="removeLevel(cIdx, lIdx)"
            >
              {{ $t('instructor.editors.irlReview.removeLevel') }}
            </AppButton>
          </div>
        </div>
      </div>
    </div>

    <!-- Default skills -->
    <div>
      <label class="mb-1 block text-xs font-medium text-muted-foreground">
        {{ $t('instructor.editors.irlReview.skillsLabel') }}
      </label>
      <input
        v-model="skillsCsv"
        type="text"
        class="w-full rounded-md border border-border bg-background px-3 py-2 text-sm text-foreground"
        :placeholder="$t('instructor.editors.irlReview.skillsPlaceholder')"
      >
    </div>

    <!-- Validation hints -->
    <ul v-if="validationErrors.length" class="space-y-1 text-xs text-error" role="alert">
      <li v-for="errKey in validationErrors" :key="errKey">{{ $t(errKey) }}</li>
    </ul>

    <!-- Dual preview verification bar -->
    <div class="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-border bg-muted/30 p-3">
      <div class="space-y-1">
        <div class="flex items-center gap-2">
          <span class="text-xs font-semibold text-foreground">
            {{ $t('instructor.editors.irlReview.preview.heading') }}
          </span>
          <AppBadge
            size="xs"
            :variant="receipt?.verified ? 'success' : 'warning'"
            data-testid="irl-preview-status"
            :data-verified="String(Boolean(receipt?.verified))"
          >
            {{ previewStatusText }}
          </AppBadge>
        </div>
        <p class="text-xs text-muted-foreground">
          {{ $t('instructor.editors.irlReview.preview.help') }}
        </p>
      </div>
      <AppButton
        type="button"
        size="xs"
        variant="outline"
        data-testid="irl-open-preview"
        :disabled="!canPreview"
        @click="emit('open-preview')"
      >
        {{ $t('instructor.editors.irlReview.preview.launchButton') }}
      </AppButton>
    </div>
  </div>
</template>

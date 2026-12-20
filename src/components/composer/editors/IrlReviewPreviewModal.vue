<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { AppAlert, AppButton, AppModal } from '@/components/ui'
import PluginHost from '@/components/plugin/PluginHost.vue'
import type { Element, IrlReviewConfig, PreviewReceipt } from '@/types'
import { computeRubricScore } from '@/utils/irlReviewConfig'

interface PreviewAttachment {
  name: string
  mime: string
  size: number
  data_b64: string
}

const props = defineProps<{
  element: Element
  config: IrlReviewConfig
  configJson: string
}>()

const emit = defineEmits<{
  close: []
  verified: [PreviewReceipt]
}>()

const { invoke } = useLocalApi()
const { t } = useI18n()

const stage = ref<'learner' | 'reviewer'>('learner')
const attachments = ref<PreviewAttachment[]>([])
const learnerNote = ref('')
const selectedLevels = ref<Record<string, string>>({})
const reviewerFeedback = ref('')
const busy = ref(false)
const error = ref('')
const completedReceipt = ref<PreviewReceipt | null>(null)

const computedScore = computed(() =>
  computeRubricScore(props.config.rubric, selectedLevels.value),
)

function isAttachment(file: unknown): file is PreviewAttachment {
  return !!file && typeof file === 'object'
    && 'name' in file && typeof file.name === 'string'
    && 'mime' in file && typeof file.mime === 'string'
    && 'data_b64' in file && typeof file.data_b64 === 'string'
    && 'size' in file && typeof file.size === 'number'
}

function textExcerpt(file: PreviewAttachment) {
  const prefix = atob(file.data_b64.slice(0, 65_536))
  return new TextDecoder().decode(Uint8Array.from(prefix, byte => byte.charCodeAt(0)))
}

async function submitLearnerPreview(submission: unknown) {
  if (busy.value) return
  if (!submission || typeof submission !== 'object' || !('files' in submission)
    || !Array.isArray(submission.files) || !submission.files.length
    || !submission.files.every(isAttachment)) {
    error.value = t('instructor.editors.irlReview.preview.attachRequired')
    return
  }
  attachments.value = submission.files
  learnerNote.value = 'comment' in submission && typeof submission.comment === 'string' ? submission.comment : ''
  busy.value = true
  error.value = ''
  try {
    const receipt = await invoke<PreviewReceipt>('irl_record_preview_step', {
      elementId: props.element.id,
      configJson: props.configJson,
      role: 'learner',
    })
    emit('verified', receipt)
    stage.value = 'reviewer'
  } catch (e) {
    error.value = String(e)
  } finally {
    busy.value = false
  }
}

async function completeReviewerPreview() {
  busy.value = true
  error.value = ''
  try {
    const receipt = await invoke<PreviewReceipt>('irl_record_preview_step', {
      elementId: props.element.id,
      configJson: props.configJson,
      role: 'reviewer',
    })
    completedReceipt.value = receipt
    emit('verified', receipt)
  } catch (e) {
    error.value = String(e)
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <AppModal open mobile-fullscreen max-width="48rem"
    :title="$t('instructor.editors.irlReview.preview.modalTitle', { title: element.title })"
    @close="emit('close')"
  >
    <div class="space-y-4">
      <p class="text-xs text-muted-foreground">
        {{ stage === 'learner' ? $t('instructor.editors.irlReview.preview.stepLearner') : $t('instructor.editors.irlReview.preview.stepReviewer') }}
      </p>
      <AppAlert variant="info" data-testid="irl-preview-isolation-notice">
        {{ $t('instructor.editors.irlReview.preview.isolationNotice') }}
      </AppAlert>

      <div v-if="stage === 'learner'" class="space-y-3">
        <PluginHost :element="element" preview class="min-h-96" @preview-submit="submitLearnerPreview" />
        <p v-if="error" class="text-xs text-error" role="alert">{{ error }}</p>
      </div>

      <!-- Step 2: Reviewer view -->
      <div v-else class="space-y-4">
        <div class="grid grid-cols-1 gap-4 md:grid-cols-2">
          <!-- Resulting sample evidence -->
          <div
            data-testid="irl-preview-reviewer-evidence"
            class="rounded-lg border border-border bg-background p-3 space-y-3"
          >
            <h4 class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
              {{ $t('instructor.editors.irlReview.preview.submittedEvidenceHeading') }}
            </h4>
            <div v-for="(file, idx) in attachments" :key="`${file.name}-${idx}`" class="space-y-1.5">
              <div class="text-xs font-medium text-foreground">{{ file.name }}</div>
              <img
                v-if="file.mime.startsWith('image/')"
                :src="`data:${file.mime};base64,${file.data_b64}`"
                :alt="$t('instructor.editors.irlReview.preview.sampleImageAlt')"
                class="max-h-48 rounded border border-border object-contain"
              >
              <audio v-else-if="file.mime.startsWith('audio/')" controls :src="`data:${file.mime};base64,${file.data_b64}`" />
              <video v-else-if="file.mime.startsWith('video/')" controls class="max-w-full" :src="`data:${file.mime};base64,${file.data_b64}`" />
              <iframe v-else-if="file.mime === 'application/pdf'" sandbox="" :title="file.name"
                class="h-72 w-full" :src="`data:application/pdf;base64,${file.data_b64}`" />
              <pre v-else-if="file.mime.startsWith('text/')" class="max-h-64 overflow-auto whitespace-pre-wrap">{{ textExcerpt(file) }}</pre>
              <a :href="`data:application/octet-stream;base64,${file.data_b64}`" :download="file.name" class="underline">{{ $t('instructor.editors.irlReview.preview.downloadEvidence') }}</a>
            </div>
            <div v-if="learnerNote.trim()" class="border-t border-border pt-2 text-xs text-foreground">
              {{ learnerNote }}
            </div>
          </div>

          <!-- Rubric & sample feedback -->
          <div class="rounded-lg border border-border bg-background p-3 space-y-3">
            <h4 class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
              {{ $t('instructor.editors.irlReview.preview.reviewerRubricHeading') }}
            </h4>
            <div
              v-for="criterion in config.rubric"
              :key="criterion.id"
              class="space-y-1.5 rounded-md border border-border/70 p-2"
            >
              <div class="text-xs font-medium text-foreground">{{ criterion.title }}</div>
              <p v-if="criterion.description" class="text-xs">{{ criterion.description }}</p>
              <div class="flex flex-wrap gap-1.5">
                <button
                  v-for="level in criterion.levels"
                  :key="level.id"
                  type="button"
                  class="rounded border px-2 py-1 text-xs"
                  :class="
                    selectedLevels[criterion.id] === level.id
                      ? 'border-primary bg-primary/10 text-primary-text'
                      : 'border-border bg-background text-foreground'
                  "
                  @click="selectedLevels = { ...selectedLevels, [criterion.id]: level.id }"
                >
                  {{ level.label }} ({{ Math.round(level.score * 100) }}%) {{ level.description }}
                </button>
              </div>
            </div>

            <div v-if="computedScore !== null" class="text-xs font-semibold text-foreground">
              {{ $t('instructor.editors.irlReview.preview.sampleScore', { percent: Math.round(computedScore * 100) }) }}
            </div>

            <div>
              <label class="mb-1 block text-xs font-medium text-muted-foreground">
                {{ $t('instructor.editors.irlReview.preview.reviewerFeedbackLabel') }}
              </label>
              <textarea
                v-model="reviewerFeedback"
                data-testid="irl-preview-reviewer-feedback"
                rows="2"
                class="w-full rounded-md border border-border bg-background p-2 text-xs text-foreground"
                :placeholder="$t('instructor.editors.irlReview.preview.reviewerFeedbackPlaceholder')"
              />
            </div>
          </div>
        </div>

        <AppAlert v-if="completedReceipt?.verified" variant="success">
          {{ $t('instructor.editors.irlReview.preview.completedNotice') }}
        </AppAlert>

        <p v-if="error" class="text-xs text-error" role="alert">{{ error }}</p>

        <div class="flex justify-between gap-2">

          <div class="flex gap-2">
            <AppButton
              v-if="!completedReceipt?.verified"
              type="button"
              size="sm"
              data-testid="irl-preview-reviewer-complete"
              :loading="busy"
              @click="completeReviewerPreview"
            >
              {{ $t('instructor.editors.irlReview.preview.completeReviewerStep') }}
            </AppButton>
            <AppButton v-else type="button" size="sm" @click="emit('close')">
              {{ $t('common.actions.done') }}
            </AppButton>
          </div>
        </div>
      </div>
    </div>
  </AppModal>
</template>

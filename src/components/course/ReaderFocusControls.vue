<script setup lang="ts">
import { computed, onUnmounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, AppModal } from '@/components/ui'
import AppSwitch from '@/components/ui/AppSwitch.vue'
import {
  FOCUS_SESSION_MINUTES,
  READER_FONT_FAMILIES,
  READER_FONT_SCALES,
  READER_LINE_HEIGHTS,
  READER_MEASURES,
  type FocusSessionMinutes,
} from '@/composables/learningPersonalizationRegistry'
import { useLearningPersonalization } from '@/composables/useLearningPersonalization'

const props = withDefaults(defineProps<{
  isTextLesson?: boolean
  isAssessment?: boolean
  compact?: boolean
}>(), {
  isTextLesson: false,
  isAssessment: false,
  compact: false,
})

const { t } = useI18n()
const prefs = useLearningPersonalization()

const open = ref(false)
const activeTab = ref<'reading' | 'focus'>(props.isTextLesson ? 'reading' : 'focus')

watch(() => props.isTextLesson, (isText) => {
  if (!open.value) activeTab.value = isText ? 'reading' : 'focus'
})

// Focus session countdown (local session timer using user's preferred length)
const remainingSeconds = ref(prefs.focusSessionMinutes.value * 60)
const timerRunning = ref(false)
let timerHandle: ReturnType<typeof setInterval> | null = null

function stopTimer() {
  if (timerHandle !== null) {
    clearInterval(timerHandle)
    timerHandle = null
  }
  timerRunning.value = false
}

watch(prefs.focusSessionMinutes, (minutes) => {
  if (!timerRunning.value) {
    remainingSeconds.value = minutes * 60
  }
})

function toggleTimer() {
  if (timerRunning.value) {
    stopTimer()
    return
  }
  if (remainingSeconds.value <= 0) {
    remainingSeconds.value = prefs.focusSessionMinutes.value * 60
  }
  timerRunning.value = true
  timerHandle = setInterval(() => {
    if (remainingSeconds.value <= 1) {
      remainingSeconds.value = 0
      stopTimer()
      return
    }
    remainingSeconds.value -= 1
  }, 1000)
}

function resetTimer() {
  stopTimer()
  remainingSeconds.value = prefs.focusSessionMinutes.value * 60
}

onUnmounted(stopTimer)

const formattedTimer = computed(() => {
  const mins = Math.floor(remainingSeconds.value / 60)
  const secs = remainingSeconds.value % 60
  return `${String(mins).padStart(2, '0')}:${String(secs).padStart(2, '0')}`
})

async function selectSessionMinutes(minutes: FocusSessionMinutes) {
  await prefs.setFocusSessionMinutes(minutes)
  if (!timerRunning.value) {
    remainingSeconds.value = minutes * 60
  }
}

async function resetAll() {
  await prefs.resetReadingFocus()
  resetTimer()
}
</script>

<template>
  <div class="inline-flex items-center gap-1.5">
    <button
      v-if="timerRunning"
      type="button"
      data-focus-timer-chip
      class="pressable inline-flex items-center gap-1 rounded-full border border-primary/30 bg-primary/10 px-2.5 py-1 text-xs font-medium tabular-nums text-primary-text"
      :aria-label="t('learn.personalization.timerPause')"
      @click="toggleTimer"
    >
      <svg class="h-3.5 w-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true">
        <path stroke-linecap="round" stroke-linejoin="round" d="M12 6v6l4 2m6-2a10 10 0 11-20 0 10 10 0 0120 0z" />
      </svg>
      <span>{{ formattedTimer }}</span>
    </button>

    <AppButton
      type="button"
      variant="ghost"
      size="sm"
      data-reader-focus-trigger
      :aria-label="t('learn.personalization.controlsButton')"
      :title="t('learn.personalization.controlsButton')"
      @click="open = true"
    >
      <svg class="h-4 w-4" :class="compact ? '' : 'md:me-1.5'" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true">
        <path stroke-linecap="round" stroke-linejoin="round" d="M12 6.042A8.967 8.967 0 006 3.75c-1.052 0-2.062.18-3 .512v14.25A8.987 8.987 0 016 18c2.305 0 4.408.867 6 2.292m0-14.25a8.966 8.966 0 016-2.292c1.052 0 2.062.18 3 .512v14.25A8.987 8.987 0 0018 18a8.967 8.967 0 00-6 2.292m0-14.25v14.25" />
      </svg>
      <span v-if="!compact" class="hidden md:inline">{{ t('learn.personalization.controlsButton') }}</span>
    </AppButton>

    <AppModal
      :open="open"
      :title="t('learn.personalization.modalTitle')"
      @close="open = false"
    >
      <div class="space-y-5">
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

        <!-- Tab bar -->
        <div role="tablist" class="grid grid-cols-2 gap-1.5 rounded-lg bg-muted/40 p-1">
          <button
            type="button"
            role="tab"
            :aria-selected="activeTab === 'reading'"
            class="pressable rounded-md px-3 py-2 text-xs font-medium transition-colors duration-(--duration-fast)"
            :class="activeTab === 'reading' ? 'bg-card text-foreground shadow-sm' : 'text-muted-foreground hover:text-foreground'"
            @click="activeTab = 'reading'"
          >
            {{ t('learn.personalization.tabReading') }}
          </button>
          <button
            type="button"
            role="tab"
            :aria-selected="activeTab === 'focus'"
            class="pressable rounded-md px-3 py-2 text-xs font-medium transition-colors duration-(--duration-fast)"
            :class="activeTab === 'focus' ? 'bg-card text-foreground shadow-sm' : 'text-muted-foreground hover:text-foreground'"
            @click="activeTab = 'focus'"
          >
            {{ t('learn.personalization.tabFocus') }}
          </button>
        </div>

        <!-- Reading preferences -->
        <div v-if="activeTab === 'reading'" class="space-y-4">
          <fieldset class="space-y-2">
            <legend class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
              {{ t('learn.personalization.fontScale') }}
            </legend>
            <div class="grid grid-cols-2 sm:grid-cols-4 gap-2">
              <button
                v-for="scale in READER_FONT_SCALES"
                :key="scale"
                type="button"
                :aria-pressed="prefs.readerFontScale.value === scale"
                class="pressable rounded-lg border px-3 py-2 text-xs font-medium transition-colors duration-(--duration-fast)"
                :class="prefs.readerFontScale.value === scale
                  ? 'border-primary bg-primary/10 text-primary-text'
                  : 'border-border bg-card text-foreground hover:bg-muted/40'"
                @click="prefs.setReaderFontScale(scale)"
              >
                {{ t(`learn.personalization.scales.${scale}`) }}
              </button>
            </div>
          </fieldset>

          <fieldset class="space-y-2">
            <legend class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
              {{ t('learn.personalization.lineHeight') }}
            </legend>
            <div class="grid grid-cols-3 gap-2">
              <button
                v-for="spacing in READER_LINE_HEIGHTS"
                :key="spacing"
                type="button"
                :aria-pressed="prefs.readerLineHeight.value === spacing"
                class="pressable rounded-lg border px-3 py-2 text-xs font-medium transition-colors duration-(--duration-fast)"
                :class="prefs.readerLineHeight.value === spacing
                  ? 'border-primary bg-primary/10 text-primary-text'
                  : 'border-border bg-card text-foreground hover:bg-muted/40'"
                @click="prefs.setReaderLineHeight(spacing)"
              >
                {{ t(`learn.personalization.lineHeights.${spacing}`) }}
              </button>
            </div>
          </fieldset>

          <fieldset class="space-y-2">
            <legend class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
              {{ t('learn.personalization.measure') }}
            </legend>
            <div class="grid grid-cols-3 gap-2">
              <button
                v-for="width in READER_MEASURES"
                :key="width"
                type="button"
                :aria-pressed="prefs.readerMeasure.value === width"
                class="pressable rounded-lg border px-3 py-2 text-xs font-medium transition-colors duration-(--duration-fast)"
                :class="prefs.readerMeasure.value === width
                  ? 'border-primary bg-primary/10 text-primary-text'
                  : 'border-border bg-card text-foreground hover:bg-muted/40'"
                @click="prefs.setReaderMeasure(width)"
              >
                {{ t(`learn.personalization.measures.${width}`) }}
              </button>
            </div>
          </fieldset>

          <fieldset class="space-y-2">
            <legend class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
              {{ t('learn.personalization.fontFamily') }}
            </legend>
            <div class="grid grid-cols-3 gap-2">
              <button
                v-for="family in READER_FONT_FAMILIES"
                :key="family"
                type="button"
                :aria-pressed="prefs.readerFontFamily.value === family"
                class="pressable rounded-lg border px-3 py-2 text-xs font-medium transition-colors duration-(--duration-fast)"
                :class="prefs.readerFontFamily.value === family
                  ? 'border-primary bg-primary/10 text-primary-text'
                  : 'border-border bg-card text-foreground hover:bg-muted/40'"
                @click="prefs.setReaderFontFamily(family)"
              >
                {{ t(`learn.personalization.fontFamilies.${family}`) }}
              </button>
            </div>
          </fieldset>

          <div
            class="reader-preview rounded-lg border border-border bg-muted/20 p-3 text-foreground"
            :style="prefs.readerCssVars.value"
          >
            <p class="reader-preview-sample">{{ t('learn.personalization.previewSample') }}</p>
          </div>
        </div>

        <!-- Focus preferences -->
        <div v-else class="space-y-4">
          <div class="flex items-center justify-between gap-4 rounded-lg border border-border bg-card/60 p-3">
            <div class="min-w-0">
              <p class="text-sm font-medium text-foreground">{{ t('learn.personalization.focusModeLabel') }}</p>
              <p class="text-xs text-muted-foreground">{{ t('learn.personalization.focusModeDesc') }}</p>
            </div>
            <AppSwitch
              :model-value="prefs.focusMode.value"
              :label="t('learn.personalization.focusModeLabel')"
              @update:model-value="prefs.setFocusMode"
            />
          </div>

          <div class="flex items-center justify-between gap-4 rounded-lg border border-border bg-card/60 p-3">
            <div class="min-w-0">
              <p class="text-sm font-medium text-foreground">{{ t('learn.personalization.autoHideLabel') }}</p>
              <p class="text-xs text-muted-foreground">{{ t('learn.personalization.autoHideDesc') }}</p>
            </div>
            <AppSwitch
              :model-value="prefs.focusAutoHideChrome.value"
              :label="t('learn.personalization.autoHideLabel')"
              @update:model-value="prefs.setFocusAutoHideChrome"
            />
          </div>

          <div class="flex items-center justify-between gap-4 rounded-lg border border-border bg-card/60 p-3">
            <div class="min-w-0">
              <p class="text-sm font-medium text-foreground">{{ t('learn.personalization.dimControlsLabel') }}</p>
              <p class="text-xs text-muted-foreground">{{ t('learn.personalization.dimControlsDesc') }}</p>
            </div>
            <AppSwitch
              :model-value="prefs.focusDimDistractions.value"
              :label="t('learn.personalization.dimControlsLabel')"
              @update:model-value="prefs.setFocusDimDistractions"
            />
          </div>

          <p v-if="isAssessment" class="text-xs text-muted-foreground">
            {{ t('learn.personalization.assessmentFocusNote') }}
          </p>

          <!-- Focus session timer -->
          <div class="space-y-3 rounded-lg border border-border bg-card/60 p-3">
            <div class="flex items-center justify-between gap-2">
              <div>
                <p class="text-sm font-medium text-foreground">{{ t('learn.personalization.focusTimerTitle') }}</p>
                <p class="text-xs text-muted-foreground">{{ t('learn.personalization.focusTimerDesc') }}</p>
              </div>
              <span class="text-lg font-semibold tabular-nums text-foreground">{{ formattedTimer }}</span>
            </div>

            <div class="grid grid-cols-4 gap-2">
              <button
                v-for="mins in FOCUS_SESSION_MINUTES"
                :key="mins"
                type="button"
                :aria-pressed="prefs.focusSessionMinutes.value === mins"
                class="pressable rounded-lg border px-2 py-1.5 text-xs font-medium transition-colors duration-(--duration-fast)"
                :class="prefs.focusSessionMinutes.value === mins
                  ? 'border-primary bg-primary/10 text-primary-text'
                  : 'border-border bg-card text-foreground hover:bg-muted/40'"
                @click="selectSessionMinutes(mins)"
              >
                {{ t('learn.player.minutes', { count: mins }) }}
              </button>
            </div>

            <div class="flex flex-wrap gap-2">
              <AppButton size="sm" @click="toggleTimer">
                {{ timerRunning ? t('learn.personalization.timerPause') : t('learn.personalization.timerStart') }}
              </AppButton>
              <AppButton variant="outline" size="sm" @click="resetTimer">
                {{ t('learn.personalization.timerReset') }}
              </AppButton>
            </div>
          </div>
        </div>

        <!-- Footer actions -->
        <div class="flex items-center justify-between border-t border-border pt-3">
          <AppButton
            variant="ghost"
            size="sm"
            data-reset-reading-focus
            :disabled="prefs.settingsUnavailable.value || !prefs.isReadingFocusModified.value"
            @click="resetAll"
          >
            {{ t('learn.personalization.resetDefaults') }}
          </AppButton>
          <AppButton size="sm" @click="open = false">
            {{ t('common.actions.done') }}
          </AppButton>
        </div>
      </div>
    </AppModal>
  </div>
</template>

<style scoped>
.reader-preview-sample {
  font-size: var(--reader-font-size, 1rem);
  line-height: var(--reader-line-height, 1.7);
  font-family: var(--reader-font-family, inherit);
}
</style>

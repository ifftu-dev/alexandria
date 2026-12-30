<script setup lang="ts">
// Settings → Personalization → Reading: how a text lesson looks, with a sample
// that follows each choice, and the way into the study notebook.
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import ReaderFocusControls from '@/components/course/ReaderFocusControls.vue'
import { AppButton, ChoiceRow } from '@/components/ui'
import { READER_FONT_FAMILIES, READER_FONT_SCALES, READER_LINE_HEIGHTS, READER_MEASURES } from '@/composables/learningPersonalizationRegistry'
import { useLearningPersonalization } from '@/composables/useLearningPersonalization'

const { t } = useI18n()
const router = useRouter()
const prefs = useLearningPersonalization()
const FACE = { sans: 'var(--font-sans)', serif: 'Georgia, serif', mono: 'var(--font-mono)' }

const family = computed({ get: () => prefs.readerFontFamily.value, set: value => void prefs.setReaderFontFamily(value) })
const scale = computed({ get: () => prefs.readerFontScale.value, set: value => void prefs.setReaderFontScale(value) })
const height = computed({ get: () => prefs.readerLineHeight.value, set: value => void prefs.setReaderLineHeight(value) })
const measure = computed({ get: () => prefs.readerMeasure.value, set: value => void prefs.setReaderMeasure(value) })
const families = computed(() => READER_FONT_FAMILIES.map(value => ({ value, label: t(`learn.personalization.fontFamilies.${value}`), style: { fontFamily: FACE[value] } })))
const scales = computed(() => READER_FONT_SCALES.map(value => ({ value, label: t(`learn.personalization.scales.${value}`) })))
const heights = computed(() => READER_LINE_HEIGHTS.map(value => ({ value, label: t(`learn.personalization.lineHeights.${value}`) })))
const measures = computed(() => READER_MEASURES.map(value => ({ value, label: t(`learn.personalization.measures.${value}`) })))
</script>

<template>
  <div class="rp" data-settings-group="learning">
    <div class="rp-page" :style="prefs.readerCssVars.value">
      <p class="rp-title">{{ t('settings.appearance.previewSampleHeading') }}</p>
      <p>{{ t('settings.appearance.previewSampleBody') }}</p>
      <p>{{ t('learn.personalization.previewSample') }}</p>
    </div>
    <div class="rp-controls">
      <ChoiceRow v-model="family" :label="t('learn.personalization.fontFamily')" :options="families" :note="t('settings.appearance.syncedShort')" test-id="reader-family" />
      <ChoiceRow v-model="scale" :label="t('learn.personalization.fontScale')" :options="scales" :note="t('settings.appearance.syncedShort')" test-id="reader-scale" />
      <ChoiceRow v-model="height" :label="t('learn.personalization.lineHeight')" :options="heights" :note="t('settings.appearance.syncedShort')" test-id="reader-height" />
      <ChoiceRow v-model="measure" :label="t('learn.personalization.measure')" :options="measures" :note="t('settings.appearance.syncedShort')" test-id="reader-measure" />
      <div class="rp-note">
        <span>{{ t('learn.planner.title') }}<small>{{ t('learn.planner.subtitle') }}</small></span>
        <ReaderFocusControls />
        <AppButton variant="outline" size="sm" data-testid="settings-open-notebook" @click="router.push('/learning/notebook')">{{ t('learn.notebook.title') }}</AppButton>
      </div>
    </div>
  </div>
</template>

<style scoped>
.rp { display: grid; gap: 2rem; }
.rp-controls { display: grid; align-content: start; gap: 1.5rem; min-width: 0; }
.rp-page { min-width: 0; padding: 1.75rem 1.5rem; border-radius: 1.125rem; border: 1px solid var(--app-border); background: var(--app-card); font-family: var(--reader-font-family); font-size: var(--reader-font-size); line-height: var(--reader-line-height); color: var(--app-foreground); }
.rp-page p { max-width: var(--reader-measure); margin: 0 0 0.9em; }
.rp-page .rp-title { font-size: 1.3em; font-weight: 650; line-height: 1.25; }
.rp-note { display: flex; flex-wrap: wrap; align-items: center; gap: 0.75rem; padding-top: 1.25rem; border-top: 1px solid var(--app-border); font-size: 0.875rem; font-weight: 600; }
.rp-note > span { flex: 1 1 14rem; }
.rp-note small { display: block; font-size: 0.8125rem; font-weight: 400; color: var(--app-muted-foreground); }
@media (min-width: 1100px) {
  .rp { grid-template-columns: minmax(0, 1fr) minmax(0, 23rem); }
  .rp-page { order: 2; align-self: start; position: sticky; top: 0.5rem; }
}
</style>

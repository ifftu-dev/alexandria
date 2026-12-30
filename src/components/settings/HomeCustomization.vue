<script setup lang="ts">
import { computed, ref, useId } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppModal, AppTabs } from '@/components/ui'
import { usePlatform } from '@/composables/usePlatform'
import type { HomeCardLayout } from '@/composables/useDisplayChoices'
import type { useHomeSectionOrder } from '@/composables/useHomeSectionOrder'
import ReaderFocusControls from '@/components/course/ReaderFocusControls.vue'
import LearningAnalyticsPanel from '@/components/learn/LearningAnalyticsPanel.vue'
import RevisionDeckPanel from '@/components/learn/RevisionDeckPanel.vue'
import StudyPlannerPanel from '@/components/learn/StudyPlannerPanel.vue'
import AppearancePanel from './AppearancePanel.vue'
import ChatEntryChoice from './ChatEntryChoice.vue'
import KeyboardGesturesSettingsPanel from './KeyboardGesturesSettingsPanel.vue'
import LanguageSelector from './LanguageSelector.vue'
import HomeSectionsPanel from './HomeSectionsPanel.vue'
import NavigationPersonalizationPanel from './NavigationPersonalizationPanel.vue'
import ProgressColorChoice from './ProgressColorChoice.vue'
import WidgetConfigPanel from './WidgetConfigPanel.vue'
import WorkspacesPanel from './WorkspacesPanel.vue'

defineProps<{
  open: boolean
  sectionOrder: ReturnType<typeof useHomeSectionOrder>
  cardLayout: HomeCardLayout
}>()
const emit = defineEmits<{ close: []; 'update:cardLayout': [HomeCardLayout] }>()

const { t } = useI18n()
const { isMobilePlatform } = usePlatform()
const tab = ref('sections')
const tabId = useId()
const tabs = computed(() => [
  { key: 'sections', label: t('dashboard.home.sections.title') },
  { key: 'widgets', label: t('settings.dashboard.customizeWidgets') },
  { key: 'navigation', label: t('settings.navigation.title') },
  { key: 'workspaces', label: t('settings.workspaces.title') },
  { key: 'appearance', label: t('settings.appearance.title') },
  { key: 'language', label: t('common.language.label') },
  { key: 'learning', label: t('dashboard.home.stats.learningShort') },
  { key: 'input', label: `${t('settings.personalization.shortcutsTitle')} · ${t('settings.personalization.input.gesturesTitle')}` },
])

const cardLayouts = [
  { value: 'row', label: 'dashboard.home.layout.row' },
  { value: 'stacked', label: 'dashboard.home.layout.stacked' },
] as const
</script>

<template>
  <AppModal
    :open="open"
    :title="t('settings.dashboard.customizeButton')"
    :max-width="isMobilePlatform ? 'none' : '52rem'"
    mobile-fullscreen
    @close="emit('close')"
  >
    <AppTabs
      v-model="tab"
      :tabs="tabs"
      :id-prefix="tabId"
      :aria-label="t('settings.dashboard.customizeButton')"
      class="customize-tabs mb-4"
    />
    <div
      v-for="{ key } in tabs"
      v-show="tab === key"
      :id="`${tabId}-panel-${key}`"
      :key="key"
      :aria-labelledby="`${tabId}-tab-${key}`"
      role="tabpanel"
    >
      <div v-if="key === 'sections'" class="space-y-4">
        <HomeSectionsPanel :section-order="sectionOrder" :active="tab === 'sections'" />
        <fieldset class="rounded-xl border border-border p-3">
          <legend class="px-1 text-sm font-semibold">{{ t('dashboard.home.sections.phoneCardLayout') }}</legend>
          <div class="flex flex-wrap gap-x-4">
            <label v-for="choice in cardLayouts" :key="choice.value" class="flex min-h-11 items-center gap-2 text-sm">
              <input
                type="radio"
                name="home-custom-card-layout"
                :value="choice.value"
                :checked="cardLayout === choice.value"
                @change="emit('update:cardLayout', choice.value)"
              >
              {{ t(choice.label) }}
            </label>
          </div>
        </fieldset>
      </div>
      <template v-else-if="key === 'widgets'">
        <p v-if="sectionOrder.customized.value" class="mb-3 text-sm text-muted-foreground">
          {{ t('dashboard.home.sections.widgetOrderHint') }}
        </p>
        <WidgetConfigPanel />
      </template>
      <NavigationPersonalizationPanel v-else-if="key === 'navigation'" :mobile-only="isMobilePlatform" include-mobile-landing />
      <WorkspacesPanel v-else-if="key === 'workspaces'" />
      <div v-else-if="key === 'appearance' && tab === key" class="space-y-7">
        <AppearancePanel />
        <ProgressColorChoice />
        <ChatEntryChoice />
      </div>
      <LanguageSelector v-else-if="key === 'language' && tab === key" />
      <div v-else-if="key === 'learning'" class="space-y-4">
        <section class="card space-y-4 p-4 sm:p-5">
          <h3 class="text-lg font-semibold text-foreground">{{ t('learn.personalization.modalTitle') }}</h3>
          <ReaderFocusControls inline is-text-lesson />
        </section>
        <StudyPlannerPanel preferences-only :snapshots="[]" />
        <RevisionDeckPanel preferences-only :questions="[]" :snapshots="[]" />
        <LearningAnalyticsPanel preferences-only :snapshots="[]" :recall-count="0" />
      </div>
      <KeyboardGesturesSettingsPanel v-else-if="key === 'input' && tab === key" />
    </div>
  </AppModal>
</template>

<style scoped>
.customize-tabs {
  gap: 0.125rem;
  overflow-x: auto;
  overscroll-behavior-inline: contain;
}

.customize-tabs :deep(.tab) {
  flex: 1 0 auto;
  min-height: 2.75rem;
  max-width: 100%;
  padding: 0.375rem 0.625rem;
  overflow-wrap: anywhere;
}

.customize-tabs :deep(.tab:focus-visible) {
  outline-offset: -2px;
}
</style>

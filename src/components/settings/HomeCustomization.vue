<script setup lang="ts">
import { ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppModal, AppTabs } from '@/components/ui'
import { usePlatform } from '@/composables/usePlatform'
import type { HomeCardLayout } from '@/composables/useDisplayChoices'
import type { useHomeSectionOrder } from '@/composables/useHomeSectionOrder'
import HomeSectionsPanel from './HomeSectionsPanel.vue'
import NavigationPersonalizationPanel from './NavigationPersonalizationPanel.vue'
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
const moreLinks = [
  { group: 'appearance', label: 'settings.appearance.title' },
  { group: 'language', label: 'common.language.label' },
  { group: 'learning', label: 'learn.personalization.modalTitle' },
] as const
const cardLayouts = [
  { value: 'row', label: 'dashboard.home.layout.row' },
  { value: 'stacked', label: 'dashboard.home.layout.stacked' },
] as const
</script>

<template>
  <AppModal
    :open="open"
    :title="t('settings.dashboard.customizeButton')"
    max-width="52rem"
    mobile-fullscreen
    @close="emit('close')"
  >
    <div class="customize-tabs mb-4">
      <AppTabs v-model="tab" :tabs="[
        { key: 'sections', label: t('dashboard.home.sections.title') },
        { key: 'widgets', label: t('settings.dashboard.customizeWidgets') },
        { key: 'tabs', label: t('settings.navigation.title') },
        { key: 'workspaces', label: t('settings.workspaces.title') },
        { key: 'more', label: t('nav.primary.more') },
      ]" />
    </div>
    <div v-show="tab === 'sections'" role="tabpanel" class="space-y-4">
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
    <div v-show="tab === 'widgets'" role="tabpanel">
      <p v-if="sectionOrder.customized.value" class="mb-3 text-sm text-muted-foreground">
        {{ t('dashboard.home.sections.widgetOrderHint') }}
      </p>
      <WidgetConfigPanel />
    </div>
    <div v-show="tab === 'tabs'" role="tabpanel">
      <NavigationPersonalizationPanel :mobile-only="isMobilePlatform" include-mobile-landing />
    </div>
    <div v-show="tab === 'workspaces'" role="tabpanel"><WorkspacesPanel /></div>
    <div v-show="tab === 'more'" role="tabpanel">
      <ul class="space-y-2">
        <li v-for="link in moreLinks" :key="link.group">
          <RouterLink
            class="flex min-h-11 items-center rounded-lg border border-border px-3 text-sm font-medium text-primary hover:bg-muted"
            :to="{ path: '/settings/personalization', query: { group: link.group } }"
            @click="emit('close')"
          >
            {{ t(link.label) }}
          </RouterLink>
        </li>
      </ul>
    </div>
  </AppModal>
</template>


<style scoped>
.customize-tabs :deep(.tabs) { flex-wrap: wrap; gap: 0.125rem; }
.customize-tabs :deep(.tab) {
  flex: 1 1 auto;
  min-height: 2.75rem;
  max-width: 100%;
  padding: 0.375rem 0.625rem;
  overflow-wrap: anywhere;
}
</style>

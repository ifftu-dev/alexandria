<script setup lang="ts">
// Settings → Personalization as five topics, one at a time, instead of one long
// page. A deep link (`?group=`) opens the topic that holds the group.
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute } from 'vue-router'
import { AppTabs } from '@/components/ui'
import AppearancePanel from '@/components/settings/AppearancePanel.vue'
import ChatEntryChoice from '@/components/settings/ChatEntryChoice.vue'
import KeyboardGesturesSettingsPanel from '@/components/settings/KeyboardGesturesSettingsPanel.vue'
import HubList from '@/components/hub/HubList.vue'
import HubRow from '@/components/hub/HubRow.vue'
import { ADD_WORKSPACE_ICON } from '@/workspaces/registry'
import ProgressColorChoice from '@/components/settings/ProgressColorChoice.vue'
import ReadingPanel from '@/components/settings/ReadingPanel.vue'
import WidgetConfigPanel from '@/components/settings/WidgetConfigPanel.vue'

type Topic = 'look' | 'reading' | 'home' | 'navigation' | 'shortcuts'
const TOPIC_OF: Record<string, Topic> = {
  appearance: 'look', language: 'look', learning: 'reading', dashboard: 'home', navigation: 'navigation', input: 'shortcuts',
}

const { t } = useI18n()
const route = useRoute()
const topic = ref<Topic>('look')
watch(() => route.query.group, (group) => {
  if (typeof group === 'string' && TOPIC_OF[group]) topic.value = TOPIC_OF[group]
}, { immediate: true })

const tabs = computed(() => (['look', 'reading', 'home', 'navigation', 'shortcuts'] as const)
  .map(key => ({ key, label: t(`settings.appearance.tabs.${key}`) })))
</script>

<template>
  <div class="ps">
    <AppTabs v-model="topic" :tabs="tabs" variant="underline" id-prefix="personalization" :aria-label="t('settings.appearance.tabs.label')" />
    <div :id="`personalization-panel-${topic}`" :key="topic" role="tabpanel" :aria-labelledby="`personalization-tab-${topic}`" class="space-y-7">
      <AppearancePanel v-if="topic === 'look'" />
      <ReadingPanel v-else-if="topic === 'reading'" />
      <template v-else-if="topic === 'home'">
        <ProgressColorChoice />
        <div data-settings-group="dashboard" class="scroll-mt-4"><WidgetConfigPanel /></div>
      </template>
      <template v-else-if="topic === 'navigation'">
        <ChatEntryChoice />
        <HubList>
          <HubRow to="/settings/workspaces" :title="t('settings.nav.sections.workspaces.label')" :detail="t('workspaces.settings.pointer')" :icon="ADD_WORKSPACE_ICON" data-testid="personalization-workspaces" />
        </HubList>
      </template>
      <div v-else data-settings-group="input" class="scroll-mt-4"><KeyboardGesturesSettingsPanel /></div>
    </div>
  </div>
</template>

<style scoped>
.ps { display: grid; gap: 1.5rem; min-width: 0; }
.ps > * { min-width: 0; }
</style>

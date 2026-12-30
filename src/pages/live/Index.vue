<script setup lang="ts">
// Live: what is on now or coming up, the learner's classes, and tutoring, as
// sections of one phone hub (`/live?tab=`). `action=` opens the section's own
// create, join, host or plan dialog.
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppTabs } from '@/components/ui'
import HubHeader from '@/components/hub/HubHeader.vue'
import LiveUpcoming from '@/components/hub/LiveUpcoming.vue'
import Classrooms from '@/pages/classrooms/Index.vue'
import Tutoring from '@/pages/tutoring/Index.vue'
import { useHubTab } from '@/composables/useHubTab'

const { t } = useI18n()
const { tab, select } = useHubTab('/live', ['upcoming', 'classes', 'tutoring'])
const tabs = computed(() => [
  { key: 'upcoming', label: t('nav.live.upcoming') },
  { key: 'classes', label: t('nav.primary.classes') },
  { key: 'tutoring', label: t('nav.primary.tutoring') },
])
</script>

<template>
  <div class="mx-auto w-full max-w-[1480px] space-y-4">
    <HubHeader :title="t('nav.primary.live')" />
    <AppTabs :model-value="tab" :tabs="tabs" variant="underline" id-prefix="live" @update:model-value="select" />
    <div :id="`live-panel-${tab}`" role="tabpanel" :aria-labelledby="`live-tab-${tab}`">
      <LiveUpcoming v-if="tab === 'upcoming'" />
      <Classrooms v-else-if="tab === 'classes'" embedded />
      <Tutoring v-else embedded />
    </div>
  </div>
</template>

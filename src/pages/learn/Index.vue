<script setup lang="ts">
// Learn: the learner's own courses and tutorials, both catalogues, and what
// they saved, as sections of one phone hub (`/learn?tab=`).
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { AppButton, AppTabs } from '@/components/ui'
import HubHeader from '@/components/hub/HubHeader.vue'
import LearnMine from '@/components/hub/LearnMine.vue'
import LearnSaved from '@/components/hub/LearnSaved.vue'
import CourseCatalogue from '@/pages/courses/Index.vue'
import { useHubTab } from '@/composables/useHubTab'

const { t } = useI18n()
const router = useRouter()
const { tab, select } = useHubTab('/learn', ['mine', 'courses', 'tutorials', 'saved'])
const tabs = computed(() => [
  { key: 'mine', label: t('nav.learn.mine') },
  { key: 'courses', label: t('courses.index.filterCourses') },
  { key: 'tutorials', label: t('courses.index.filterTutorials') },
  { key: 'saved', label: t('nav.learn.saved') },
])
</script>

<template>
  <div class="mx-auto w-full max-w-[1480px] space-y-4">
    <HubHeader :title="t('nav.primary.courses')">
      <AppButton variant="ghost" size="sm" class="min-h-11" data-testid="learn-goals" @click="router.push('/goals')">{{ t('nav.primary.goals') }}</AppButton>
    </HubHeader>
    <AppTabs :model-value="tab" :tabs="tabs" variant="underline" id-prefix="learn" @update:model-value="select" />
    <div :id="`learn-panel-${tab}`" role="tabpanel" :aria-labelledby="`learn-tab-${tab}`">
      <LearnMine v-if="tab === 'mine'" @browse="select('courses')" />
      <LearnSaved v-else-if="tab === 'saved'" />
      <!-- One catalogue for both kinds, so switching between them does not load it again. -->
      <CourseCatalogue v-else :kind="tab === 'courses' ? 'course' : 'tutorial'" />
    </div>
  </div>
</template>

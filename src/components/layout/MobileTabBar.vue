<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter, useRoute } from 'vue-router'

import { useMode } from '@/composables/useMode'

const { mode } = useMode()
const { t } = useI18n()
const router = useRouter()
const route = useRoute()

interface Tab {
  label: string
  path: string
  icon: string
}

const tabs = computed<Tab[]>(() => mode.value === 'instructor' ? [
  { label: t('instructor.workspace.courses'), path: '/instructor/courses', icon: 'M3 5q4-2 9 1 5-3 9-1v14q-4-2-9 1-5-3-9-1zM12 6v14' },
  { label: t('nav.primary.inbox'), path: '/instructor/inbox', icon: 'M3 15l3-10h12l3 10v5H3zM3 15h5l2 2h4l2-2h5' },
  { label: t('instructor.workspace.team'), path: '/instructor/team', icon: 'M16 21v-2a5 5 0 00-10 0v2M15 5a3.5 3.5 0 11-7 0 3.5 3.5 0 017 0zM20 19a5 5 0 00-3-4' },
] : [
  {
    label: t('nav.primary.home'),
    path: '/home',
    icon: 'M3 12l2-2m0 0l7-7 7 7M5 10v10a1 1 0 001 1h3m10-11l2 2m-2-2v10a1 1 0 01-1 1h-3m-6 0a1 1 0 001-1v-4a1 1 0 011-1h2a1 1 0 011 1v4a1 1 0 001 1m-6 0h6',
  },
  {
    label: t('nav.sections.liveTutoring'),
    path: '/tutoring',
    icon: 'M15 10l4.553-2.276A1 1 0 0121 8.618v6.764a1 1 0 01-1.447.894L15 14M5 18h8a2 2 0 002-2V8a2 2 0 00-2-2H5a2 2 0 00-2 2v8a2 2 0 002 2z',
  },
  {
    label: t('nav.sections.classrooms'),
    path: '/classrooms',
    icon: 'M12 6.253v13m0-13C10.832 5.477 9.246 5 7.5 5S4.168 5.477 3 6.253v13C4.168 18.477 5.754 18 7.5 18s3.332.477 4.5 1.253m0-13C13.168 5.477 14.754 5 16.5 5c1.747 0 3.332.477 4.5 1.253v13C19.832 18.477 18.247 18 16.5 18c-1.746 0-3.332.477-4.5 1.253',
  },
  {
    label: t('nav.sections.skillGraph'),
    path: '/skills',
    icon: 'M9 12l2 2 4-4M7.835 4.697a3.42 3.42 0 0 0 1.946-.806 3.42 3.42 0 0 1 4.438 0 3.42 3.42 0 0 0 1.946.806 3.42 3.42 0 0 1 3.138 3.138 3.42 3.42 0 0 0 .806 1.946 3.42 3.42 0 0 1 0 4.438 3.42 3.42 0 0 0-.806 1.946 3.42 3.42 0 0 1-3.138 3.138 3.42 3.42 0 0 0-1.946.806 3.42 3.42 0 0 1-4.438 0 3.42 3.42 0 0 0-1.946-.806 3.42 3.42 0 0 1-3.138-3.138 3.42 3.42 0 0 0-.806-1.946 3.42 3.42 0 0 1 0-4.438 3.42 3.42 0 0 0 .806-1.946 3.42 3.42 0 0 1 3.138-3.138z',
  },
])

function isActive(path: string) {
  if (path === '/instructor/inbox' && route.path.startsWith('/instructor/review/')) return true
  return route.path === path || route.path.startsWith(path + '/')
}

function navigate(path: string) {
  router.push(path)
}

</script>

<template>
  <div class="hide-with-keyboard md:hidden fixed bottom-0 start-0 end-0 z-40">
    <nav class="flex items-stretch border-t border-border bg-card safe-area-bottom">
      <button
        v-for="tab in tabs"
        :key="tab.path"
        class="tab-item pressable selection-indicator flex flex-1 flex-col items-center justify-center gap-0.5 pt-2 pb-1"
        :class="isActive(tab.path) ? 'text-primary' : 'text-muted-foreground'"
        :aria-current="isActive(tab.path) ? 'page' : undefined"
        @click="navigate(tab.path)"
      >
        <svg class="w-5 h-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" :stroke-width="isActive(tab.path) ? 2.25 : 1.75">
          <path stroke-linecap="round" stroke-linejoin="round" :d="tab.icon" />
        </svg>
        <span class="text-[0.6rem] font-medium leading-tight">{{ tab.label }}</span>
      </button>
    </nav>
  </div>
</template>

<style scoped>
/* The shared selection indicator, shaped as a pill behind the icon. */
.tab-item::before {
  inset: 0.25rem auto auto 50%;
  width: 3.5rem;
  height: 1.75rem;
  translate: -50% 0;
  border-radius: 9999px;
  --selection-background: color-mix(in srgb, var(--app-primary) 12%, transparent);
}
</style>

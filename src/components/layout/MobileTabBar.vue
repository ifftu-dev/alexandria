<script setup lang="ts">
import { computed } from 'vue'
import { instructorPhoneTabs, phoneTabs } from '@/layouts/phoneNavigation'
import { useHaptics } from '@/composables/useHaptics'
import { useI18n } from 'vue-i18n'
import { useRouter, useRoute } from 'vue-router'

import { useAccountStatus } from '@/composables/useAccountStatus'

import { useMode } from '@/composables/useMode'

const { mode } = useMode()
const { isParent } = useAccountStatus()
const { t } = useI18n()
const router = useRouter()
const route = useRoute()
const haptics = useHaptics()
const tabs = computed(() => {
  if (mode.value === 'instructor') return instructorPhoneTabs
  if (!isParent.value) return phoneTabs
  return [phoneTabs[0], {
    labelKey: 'nav.primary.myChildren' as const, path: '/guardian',
    icon: 'M12 6C8 4 5 4 2 5v14c3-1 6-1 10 1 4-2 7-2 10-1V5c-3-1-6-1-10 1Zm0 0v14',
  }, ...phoneTabs.slice(1)]
})

function isActive(path: string) {
  if (path === '/instructor/inbox' && route.path.startsWith('/instructor/review/')) return true
  return route.path === path || route.path.startsWith(path + '/')
}

function navigate(path: string) {
  // A selection tick only when the tab actually changes.
  if (!isActive(path)) void haptics.tabChanged()
  router.push(path)
}

</script>

<template>
  <!-- In flow at the foot of the shell, so content above ends exactly at its top edge. -->
  <div class="hide-with-keyboard md:hidden relative z-40 shrink-0">
    <nav class="flex items-stretch border-t border-border bg-card safe-area-bottom">
      <button
        v-for="tab in tabs"
        :key="tab.path"
        class="tab-item pressable selection-indicator flex flex-1 min-w-0 flex-col items-center justify-center pt-2 pb-1"
        :class="isActive(tab.path) ? 'text-primary' : 'text-muted-foreground'"
        :aria-current="isActive(tab.path) ? 'page' : undefined"
        @click="navigate(tab.path)"
      >
        <svg class="w-5 h-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" :stroke-width="isActive(tab.path) ? 2.25 : 1.75">
          <path stroke-linecap="round" stroke-linejoin="round" :d="tab.icon" />
        </svg>
        <span class="max-w-full truncate px-1 text-[0.6875rem] font-medium leading-[0.875rem]">{{ t(tab.labelKey) }}</span>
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

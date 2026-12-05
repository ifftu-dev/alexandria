<script setup lang="ts">
import { phoneTabs } from '@/layouts/phoneNavigation'
import { useI18n } from 'vue-i18n'
import { useRouter, useRoute } from 'vue-router'

const { t } = useI18n()
const router = useRouter()
const route = useRoute()

function isActive(path: string) {
  return route.path === path || route.path.startsWith(path + '/')
}

function navigate(path: string) {
  router.push(path)
}

</script>

<template>
  <!-- In flow at the foot of the shell, so content above ends exactly at its top edge. -->
  <div class="hide-with-keyboard md:hidden relative z-40 shrink-0">
    <nav class="flex items-stretch border-t border-border bg-card safe-area-bottom">
      <button
        v-for="tab in phoneTabs"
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

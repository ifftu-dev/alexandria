<script setup lang="ts">
import { useHaptics } from '@/composables/useHaptics'
import { useI18n } from 'vue-i18n'
import { useRouter, useRoute } from 'vue-router'
import { useSetting } from '@/composables/useSettings'
import { useNavigationLayout, type NavDestination } from '@/composables/useNavigationLayout'

const { t } = useI18n()
const router = useRouter()
const route = useRoute()
const haptics = useHaptics()
const { mobileTabs } = useNavigationLayout()
const guardianStartScreen = useSetting<string>('guardian.start_screen')

function effectiveGuardianTab(): string {
  const q = route.query.tab
  if (typeof q === 'string' && q) return q
  return guardianStartScreen.ref.value === 'planner' ? 'planner' : 'notebooks'
}

function isActive(tab: NavDestination): boolean {
  const [basePath, queryPart] = tab.path.split('?')
  if (basePath === '/guardian') {
    if (route.path === '/guardian') {
      const expectedTab = queryPart ? new URLSearchParams(queryPart).get('tab') : 'notebooks'
      return effectiveGuardianTab() === expectedTab
    }
    // Child detail pages highlight the Children tab.
    if (route.path.startsWith('/guardian/child/')) {
      return tab.id === 'guardian-children'
    }
    return false
  }
  if (queryPart) {
    const expectedTab = new URLSearchParams(queryPart).get('tab')
    return route.path === basePath && route.query.tab === expectedTab
  }
  if (tab.id === 'goals' && (route.path === '/skills' || route.path.startsWith('/skills/'))) {
    // Goals includes Skills when Skills isn't its own pinned tab.
    return !mobileTabs.value.some((item) => item.id === 'skills')
  }
  if (tab.path === '/instructor/inbox' && route.path.startsWith('/instructor/review/')) return true
  if (tab.path === '/instructor') return route.path === '/instructor'
  return route.path === basePath || route.path.startsWith(basePath + '/')
}

function navigate(path: string, tab: NavDestination) {
  // A selection tick only when the tab actually changes.
  if (!isActive(tab)) void haptics.tabChanged()
  void router.push(path)
}
</script>

<template>
  <!-- In flow at the foot of the shell, so content above ends exactly at its top edge. -->
  <div class="hide-with-keyboard md:hidden relative z-40 shrink-0">
    <nav class="flex items-stretch border-t border-border bg-card safe-area-bottom" :aria-label="t('settings.navigation.mobileTitle')">
      <button
        v-for="tab in mobileTabs"
        :key="tab.id"
        class="tab-item pressable selection-indicator flex flex-1 min-w-0 min-h-[44px] flex-col items-center justify-center gap-0.5 pt-1.5 pb-1"
        :class="isActive(tab) ? 'text-primary' : 'text-muted-foreground'"
        :aria-current="isActive(tab) ? 'page' : undefined"
        :data-testid="`mobile-tab-${tab.id}`"
        @click="navigate(tab.path, tab)"
      >
        <svg v-if="tab.icon" class="w-5 h-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" :stroke-width="isActive(tab) ? 2.25 : 1.75">
          <path stroke-linecap="round" stroke-linejoin="round" :d="tab.icon" />
        </svg>
        <svg v-else class="w-5 h-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" :stroke-width="isActive(tab) ? 2.25 : 1.75">
          <circle cx="12" cy="12" r="8.25" />
          <circle cx="12" cy="12" r="4.5" />
          <circle cx="12" cy="12" r="0.75" fill="currentColor" />
        </svg>
        <span class="max-w-full truncate px-1 text-[0.6875rem] font-medium leading-[0.875rem]">{{ t(tab.mobileLabelKey ?? tab.labelKey) }}</span>
      </button>
    </nav>
  </div>
</template>

<style scoped>
/* Anchor the selection to the bar edge, clear of the icon and label. */
.tab-item::before {
  inset: -1px auto auto 50%;
  width: min(2rem, 50%);
  height: 3px;
  translate: -50% 0;
  border-radius: 0 0 3px 3px;
  --selection-background: currentColor;
}

.tab-item[aria-current] > span { font-weight: 600; }
</style>

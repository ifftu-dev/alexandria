<script setup lang="ts">
import { computed } from 'vue'
import { useHaptics } from '@/composables/useHaptics'
import { useChat } from '@/composables/useChat'
import { useChatAvailability } from '@/composables/useChatAvailability'
import { useI18n } from 'vue-i18n'
import { useRouter, useRoute } from 'vue-router'
import { useSetting } from '@/composables/useSettings'
import { useNavigationLayout, type NavDestination } from '@/composables/useNavigationLayout'

const { t } = useI18n()
const router = useRouter()
const route = useRoute()
const haptics = useHaptics()
const { mobileTabs, askTab } = useNavigationLayout()
const chat = useChat()
const { restricted: chatRestricted } = useChatAvailability()

// The raised Ask tab sits in the middle of the bar (Home, Learn, Ask, Live,
// More), so it is in reach of either thumb.
type BarItem = { kind: 'tab', tab: NavDestination } | { kind: 'ask' }
const items = computed<BarItem[]>(() => {
  const tabs: BarItem[] = mobileTabs.value.map((tab) => ({ kind: 'tab', tab }))
  if (!askTab.value) return tabs
  tabs.splice(Math.floor(tabs.length / 2), 0, { kind: 'ask' })
  return tabs
})

function openAsk() {
  if (chatRestricted.value) return
  void haptics.tabChanged()
  chat.setOpen(true)
}
const guardianStartScreen = useSetting<string>('guardian.start_screen')

function effectiveGuardianTab(): string {
  const q = route.query.tab
  if (typeof q === 'string' && q) return q
  return guardianStartScreen.ref.value === 'planner' ? 'planner' : 'notebooks'
}

const under = (path: string) => route.path === path || route.path.startsWith(`${path}/`)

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
  // A tab also stands for the sections it includes, unless one has its own tab.
  const included = tab.alsoActiveOn?.find((path) => under(path))
  if (included) return !mobileTabs.value.some((item) => item.path === included)
  if (tab.path === '/instructor/inbox' && route.path.startsWith('/instructor/review/')) return true
  if (tab.path === '/instructor') return route.path === '/instructor'
  return under(basePath!)
}

function navigate(path: string, tab: NavDestination) {
  // A selection tick only when the tab actually changes.
  if (!isActive(tab)) void haptics.tabChanged()
  void router.push(path)
}
</script>

<template>
  <!-- Reserve the dock and gesture inset in flow, including the raised Ask target. -->
  <div class="mobile-dock hide-with-keyboard md:hidden relative z-40 shrink-0">
    <nav class="flex min-h-[55px] items-stretch rounded-2xl border border-border bg-card" :aria-label="t('settings.navigation.mobileTitle')">
      <template v-for="item in items" :key="item.kind === 'ask' ? 'ask' : item.tab.id">
      <button
        v-if="item.kind === 'ask'"
        type="button"
        class="ask-tab pressable flex flex-1 min-w-0 min-h-[44px] flex-col items-center justify-end gap-0.5 pb-1.5"
        :class="chatRestricted ? 'text-muted-foreground' : 'text-primary'"
        :disabled="chatRestricted"
        :aria-label="chatRestricted ? t('chat.paused') : undefined"
        aria-haspopup="dialog"
        data-testid="mobile-tab-ask"
        @click="openAsk"
      >
        <!-- Label first, like every tab; the disc is ordered above it. -->
        <span class="max-w-full truncate px-1 text-[0.6875rem] font-semibold leading-[0.875rem]">{{ t('nav.primary.ask') }}</span>
        <span class="ask-tab__disc" aria-hidden="true">
          <svg class="h-5 w-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"><path d="M4 5h16v11H8l-4 4z" /></svg>
        </span>
      </button>
      <button
        v-else
        class="tab-item pressable selection-indicator flex flex-1 min-w-0 min-h-[44px] flex-col items-center justify-center gap-0.5 pt-1.5 pb-1"
        :class="isActive(item.tab) ? 'text-primary' : 'text-muted-foreground'"
        :aria-current="isActive(item.tab) ? 'page' : undefined"
        :data-testid="`mobile-tab-${item.tab.id}`"
        @click="navigate(item.tab.path, item.tab)"
      >
        <svg v-if="item.tab.icon" class="w-5 h-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" :stroke-width="isActive(item.tab) ? 2.25 : 1.75">
          <path stroke-linecap="round" stroke-linejoin="round" :d="item.tab.icon" />
        </svg>
        <svg v-else class="w-5 h-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" :stroke-width="isActive(item.tab) ? 2.25 : 1.75">
          <circle cx="12" cy="12" r="8.25" />
          <circle cx="12" cy="12" r="4.5" />
          <circle cx="12" cy="12" r="0.75" fill="currentColor" />
        </svg>
        <span class="max-w-full truncate px-1 text-[0.6875rem] font-medium leading-[0.875rem]">{{ t(item.tab.mobileLabelKey ?? item.tab.labelKey) }}</span>
      </button>
      </template>
    </nav>
  </div>
</template>

<style scoped>
.mobile-dock {
  padding: 0.875rem clamp(8px, 3vw, 12px) max(10px, var(--sab, env(safe-area-inset-bottom)));
}
.mobile-dock::before {
  content: '';
  position: absolute;
  inset: -1rem 0 100%;
  background: linear-gradient(transparent, var(--app-background));
  pointer-events: none;
}
.mobile-dock nav {
  box-shadow: 0 2px 4px rgb(0 0 0 / 5%), 0 8px 22px -7px rgb(0 0 0 / 23%);
}

/* Let longer translations borrow room from short neighbouring labels.
   Keep equal columns whenever the labels already fit. */
.tab-item:not(:lang(en)), .ask-tab:not(:lang(en)) { min-inline-size: min-content; }
:is(.tab-item, .ask-tab):not(:lang(en)) > .truncate {
  max-inline-size: 21vw;
  padding-inline: 1px;
  line-height: 1.45;
}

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

/* The raised Ask tab: a disc that rises above the bar's top edge, ringed in
   the page background so it reads as cut out of the bar. */
.ask-tab { position: relative; }
.ask-tab__disc {
  order: -1;
  display: grid;
  place-items: center;
  width: 2.875rem;
  height: 2.875rem;
  margin-top: -0.9375rem; /* 14px of lift plus the bar border at default scale. */
  border-radius: 9999px;
  background: var(--app-primary);
  color: var(--app-primary-foreground, #fff);
  border: 3px solid var(--app-background);
  box-shadow: 0 6px 16px -6px color-mix(in srgb, var(--app-primary) 70%, transparent);
}
.ask-tab:disabled .ask-tab__disc {
  background: var(--app-muted);
  color: var(--app-muted-foreground);
  box-shadow: none;
}
</style>

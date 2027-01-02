<script setup lang="ts">
import { useHaptics } from '@/composables/useHaptics'
import { useChat } from '@/composables/useChat'
import { useChatAvailability } from '@/composables/useChatAvailability'
import { useI18n } from 'vue-i18n'
import { useRouter, useRoute } from 'vue-router'
import { useSetting } from '@/composables/useSettings'
import { isDestinationActive, tabWorkspace, useNavigationLayout, type NavTab } from '@/composables/useNavigationLayout'

const { t } = useI18n()
const router = useRouter()
const route = useRoute()
const haptics = useHaptics()
const { mobileTabs, askTab, open } = useNavigationLayout()
const chat = useChat()
const { restricted: chatRestricted } = useChatAvailability()

function openAsk() {
  if (chatRestricted.value) return
  void haptics.tabChanged()
  chat.setOpen(true)
}
const guardianStartScreen = useSetting<string>('guardian.start_screen')

const isActive = (tab: NavTab) => isDestinationActive(
  tab, route, mobileTabs.value, guardianStartScreen.ref.value === 'planner' ? 'planner' : 'notebooks',
)

function navigate(path: string, tab: NavTab) {
  // A selection tick only when the tab actually changes.
  if (!isActive(tab)) void haptics.tabChanged()
  const workspace = tabWorkspace(tab.id)
  if (workspace) open(workspace)
  void router.push(path)
}
</script>

<template>
  <!-- Reserve the dock and gesture inset in flow. Ask stands apart from the tabs:
       it opens chat over the current page instead of going somewhere. -->
  <div class="mobile-dock hide-with-keyboard md:hidden relative z-40 flex shrink-0 items-stretch gap-2">
    <nav class="dock-surface flex min-w-0 flex-1 items-stretch rounded-full p-1" :aria-label="t('settings.navigation.mobileTitle')">
      <button
        v-for="tab in mobileTabs"
        :key="tab.id"
        class="tab-item pressable selection-indicator flex flex-1 min-w-0 min-h-[48px] flex-col items-center justify-center gap-0.5 rounded-full py-1"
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
    <button
      v-if="askTab"
      type="button"
      class="ask-button dock-surface pressable grid shrink-0 place-items-center rounded-full"
      :class="chatRestricted ? 'text-muted-foreground' : 'text-primary'"
      :disabled="chatRestricted"
      :aria-label="chatRestricted ? t('chat.paused') : t('nav.primary.ask')"
      aria-haspopup="dialog"
      data-testid="mobile-tab-ask"
      @click="openAsk"
    >
      <svg class="h-6 w-6" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" aria-hidden="true"><path d="M4 5h16v11H8l-4 4z" /></svg>
    </button>
  </div>
</template>

<style scoped>
.mobile-dock {
  padding: 0.375rem clamp(8px, 3vw, 12px) max(10px, var(--sab, env(safe-area-inset-bottom)));
}
.mobile-dock::before {
  content: '';
  position: absolute;
  inset: -1rem 0 100%;
  background: linear-gradient(transparent, var(--app-background));
  pointer-events: none;
}
.dock-surface {
  border: 1px solid var(--app-border);
  background: var(--app-card);
  box-shadow: 0 2px 4px rgb(0 0 0 / 5%), 0 8px 22px -7px rgb(0 0 0 / 23%);
}

/* Let a long label borrow room from short neighbours.
   Keep equal columns whenever the labels already fit. */
.tab-item { min-inline-size: min-content; }
.tab-item > .truncate { max-inline-size: 21vw; }
.tab-item:not(:lang(en)) > .truncate {
  padding-inline: 1px;
  line-height: 1.45;
}

.tab-item { --selection-background: color-mix(in srgb, currentColor 12%, transparent); }
.tab-item[aria-current] > span { font-weight: 600; }

/* A circle as tall as the tabs beside it. */
.ask-button {
  inline-size: 3.625rem;
  min-block-size: 3.625rem;
}
</style>

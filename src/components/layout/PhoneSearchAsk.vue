<script setup lang="ts">
// The phone's "Search or ask anything" field, at the top of each tab's root
// page when chat opens from search (`ui.chat_entry` = `search`). It opens the
// search palette, which offers to ask what was typed. It scrolls with the
// page, so it costs no fixed chrome.
import { useI18n } from 'vue-i18n'
import { useOmniSearch } from '@/composables/useOmniSearch'

const { t } = useI18n()
const omniSearch = useOmniSearch()
</script>

<template>
  <button
    type="button"
    class="phone-search-ask pressable"
    data-testid="phone-search-ask"
    :disabled="omniSearch.blocked.value"
    @click="omniSearch.open()"
  >
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true">
      <path stroke-linecap="round" stroke-linejoin="round" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z" />
    </svg>
    <span class="truncate">{{ t('nav.topbar.searchOrAsk') }}</span>
  </button>
</template>

<style scoped>
.phone-search-ask {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  width: 100%;
  min-height: 2.75rem;
  padding: 0 0.875rem;
  border: 1px solid var(--app-border);
  border-radius: 9999px;
  background: var(--app-card);
  color: var(--app-muted-foreground);
  font-size: 0.875rem;
  text-align: start;
  --press-scale: 0.99;
}
.phone-search-ask svg {
  width: 1.125rem;
  height: 1.125rem;
  flex: none;
  color: var(--app-primary-ink);
}
</style>

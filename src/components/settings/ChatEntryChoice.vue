<script setup lang="ts">
// Where chat opens from.
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { ChoiceRow } from '@/components/ui'
import { CHAT_ENTRIES, useChatEntry } from '@/composables/useDisplayChoices'

const { t } = useI18n()
const entry = useChatEntry()
const options = computed(() => CHAT_ENTRIES.map(value => ({ value, label: t(`settings.appearance.chatEntries.${value}`) })))
</script>

<template>
  <ChoiceRow v-model="entry" :label="t('settings.appearance.chatEntryLabel')" :hint="t('settings.appearance.chatEntryHint')" :options="options" :note="t('settings.appearance.syncedShort')" test-id="appearance-chat-entry" />
</template>

<script setup lang="ts">
import { useI18n } from 'vue-i18n'
import type { ChatModelChoices } from '@/types'

defineProps<{ choices: ChatModelChoices }>()
const model = defineModel<string>({ required: true })
const { t } = useI18n()
</script>

<template>
  <div v-if="choices.suggested && !model.trim()" data-model-suggestion class="connect-suggest" role="region" :aria-label="t('chat.connection.suggestedLabel')">
    <div class="min-w-0 flex-1">
      <div class="connect-suggest-head">
        <span class="connect-suggest-tag">{{ t('chat.connection.suggestedLabel') }}</span>
        <span class="connect-suggest-id">{{ choices.suggested }}</span>
      </div>
      <p class="connect-suggest-reason">{{ t('chat.connection.suggestedReason') }}</p>
    </div>
    <button
      type="button"
      class="connect-suggest-use pressable"
      @click="model = choices.suggested"
    >{{ t('chat.connection.useSuggested') }}</button>
  </div>
  <div v-if="choices.models.length" class="connect-models" role="group" :aria-label="t('chat.connection.availableModels')">
    <button
      v-for="id in choices.models"
      :key="id"
      type="button"
      data-model-option
      class="connect-model-opt"
      :aria-pressed="model === id"
      @click="model = id"
    >{{ id }}</button>
  </div>
</template>

<style scoped>
.connect-suggest { display: flex; align-items: flex-start; gap: 0.75rem; padding: 0.625rem 0.75rem; border-radius: 0.75rem; border: 1px solid color-mix(in srgb, var(--app-primary) 32%, var(--app-border)); background: color-mix(in srgb, var(--app-primary) 8%, var(--app-card)); }
.connect-suggest-head { display: flex; flex-wrap: wrap; align-items: center; gap: 0.375rem; }
.connect-suggest-tag { display: inline-flex; align-items: center; padding: 0.0625rem 0.4375rem; border-radius: 999px; background: color-mix(in srgb, var(--app-primary) 16%, transparent); color: var(--app-primary-ink); font-size: 0.75rem; font-weight: 600; letter-spacing: 0.01em; }
.connect-suggest-id { font-family: var(--font-mono); font-size: 0.78125rem; font-weight: 600; color: var(--app-foreground); overflow-wrap: anywhere; }
.connect-suggest-reason { margin: 0.25rem 0 0; font-size: 0.75rem; line-height: 1.4; color: var(--app-muted-foreground); }
.connect-suggest-use { flex: none; align-self: center; min-height: 2rem; padding: 0 0.75rem; border-radius: 999px; background: var(--app-primary); color: var(--app-primary-foreground); font-size: 0.78125rem; font-weight: 600; }
.connect-suggest-use:hover { background: var(--app-primary-hover); }
.connect-models { display: flex; flex-direction: column; gap: 0.125rem; max-height: 10.5rem; overflow-y: auto; padding: 0.25rem; border-radius: 0.625rem; border: 1px solid var(--app-border); background: var(--app-card); }
.connect-model-opt { display: block; flex: none; width: 100%; min-width: 0; padding: 0.375rem 0.5rem; border-radius: 0.4375rem; text-align: start; font-family: var(--font-mono); font-size: 0.78125rem; line-height: 1.4; color: var(--app-foreground); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.connect-model-opt:hover { background: var(--app-muted); }
.connect-model-opt[aria-pressed="true"] { background: color-mix(in srgb, var(--app-primary) 14%, transparent); color: var(--app-primary-ink); font-weight: 600; }
</style>

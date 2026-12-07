<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
const props = defineProps<{ date?: string | null }>()
const { locale } = useI18n()
const instant = computed(() => {
  if (!props.date) return null
  const date = new Date(props.date.includes('T') ? props.date : props.date.replace(' ', 'T') + 'Z')
  return Number.isNaN(date.getTime()) ? null : date
})
</script>
<template>
  <small class="block text-xs text-muted-foreground">
    <time v-if="instant" :datetime="instant.toISOString()">
      {{ $t('guardian.notebook.received', { time: instant.toLocaleString(locale, { dateStyle: 'medium', timeStyle: 'short' }) }) }}
    </time>
    <template v-else>{{ $t('guardian.notebook.nothing') }}</template>
  </small>
</template>

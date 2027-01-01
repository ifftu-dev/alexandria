<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { CourseCopyingRuling } from '@/types'
const props = defineProps<{ ruling: CourseCopyingRuling }>()
const { t, locale } = useI18n()
const date = computed(() => new Date(props.ruling.at * 1000).toLocaleDateString(locale.value, { month: 'short', day: 'numeric' }))
</script>
<template>
  <section class="flex items-start gap-3 rounded-xl border border-warning/40 bg-warning/10 p-4" role="note">
    <svg class="mt-0.5 h-5 w-5 shrink-0" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><path d="M12 4 2.5 20h19z" stroke-linejoin="round" /><path d="M12 10v4M12 17h.01" stroke-linecap="round" /></svg>
    <div class="min-w-0 text-sm">
      <p class="font-semibold">{{ $t('governance.courseRuling.title') }}</p>
      <i18n-t keypath="governance.courseRuling.body" tag="p" scope="global" class="mt-0.5 text-muted-foreground">
        <template #council>{{ ruling.council }}</template>
        <template #date>{{ date }}</template>
        <template #source><router-link :to="`/courses/${ruling.source_id}`" class="font-medium text-primary hover:underline">{{ ruling.source_title }}</router-link></template>
        <template #author>{{ ruling.source_author ?? t('governance.someone') }}</template>
      </i18n-t>
      <p class="mt-2"><router-link :to="`/community/reports/${ruling.report_id}`" class="font-medium text-primary hover:underline">{{ $t('governance.courseRuling.see') }}</router-link></p>
    </div>
  </section>
</template>

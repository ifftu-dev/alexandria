<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import type { InboxItem } from '@/types'

const props = defineProps<{ item: InboxItem }>()
const { t, locale } = useI18n()
const href = computed(() => {
  const { target_id, review_course_id, reviewer_did } = props.item
  return { path: '/instructor/review/' + encodeURIComponent(target_id),
    query: review_course_id ? { course: review_course_id, ...(!reviewer_did && { claim: '1' }) } : {} }
})
const wait = computed(() => {
  const raw = props.item.created_at
  const utc = /^\d{4}-\d{2}-\d{2} \d{2}:\d{2}:\d{2}$/.test(raw) ? raw.replace(' ', 'T') + 'Z' : raw
  const timestamp = Date.parse(utc)
  if (!Number.isFinite(timestamp)) return raw
  const minutes = Math.max(0, Math.floor((Date.now() - timestamp) / 60000))
  const format = new Intl.RelativeTimeFormat(locale.value, { numeric: 'auto' })
  if (minutes < 60) return format.format(-minutes, 'minute')
  if (minutes < 1440) return format.format(-Math.floor(minutes / 60), 'hour')
  return format.format(-Math.floor(minutes / 1440), 'day')
})
const kind = computed(() => {
  switch (props.item.subtitle) {
    case 'Decision conflict': return t('instructor.workspace.conflict')
    case 'Escalated review': return t('instructor.workspace.escalated')
    case 'Grade recommendation': return t('instructor.workspace.recommended')
    default: return props.item.subtitle
  }
})
</script>

<template>
  <RouterLink :to="href" class="block min-w-0 space-y-1 rounded-xl border border-border bg-card p-4 text-foreground hover:border-primary">
    <strong class="block break-words">{{ item.title }}</strong>
    <span class="block break-all text-sm">{{ kind }} · {{ item.reviewer_did || $t('instructor.workspace.unassigned') }}</span>
    <span class="block text-xs text-muted-foreground">{{ $t('instructor.workspace.received', { time: wait }) }}</span>
    <span v-if="item.delivery" class="block text-sm">{{ $t('instructor.workspace.delivery.' + item.delivery) }}</span>
    <span class="block text-sm font-medium text-primary">{{ $t(item.reviewer_did ? 'instructor.workspace.open' : 'instructor.workspace.claim') }}</span>
  </RouterLink>
</template>

<script setup lang="ts">
import { computed, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import type { InboxItem } from '@/types'
import { useStaffNames } from '@/composables/useStaffNames'
import CourseThumb, { type ThumbCourse } from './CourseThumb.vue'

const props = defineProps<{
  item: InboxItem
  /** The course the work belongs to, for its cover and name. */
  course?: (ThumbCourse & { title?: string | null }) | null
}>()
const { t, locale } = useI18n()
const staff = useStaffNames()
watch(() => props.item.reviewer_did, did => { void staff.ensure([did]) }, { immediate: true })
const courseId = computed(() => props.item.review_course_id ?? props.item.course_id ?? props.item.id)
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
const kind = computed(() => props.item.review_reason
  ? t(`instructor.workspace.${props.item.review_reason}`)
  : props.item.subtitle)
</script>

<template>
  <RouterLink :to="href" class="pressable flex min-w-0 items-center gap-3 rounded-xl border border-border bg-card p-2.5 text-foreground hover:border-primary/50 sm:p-3">
    <CourseThumb :course="course ?? { id: courseId }" class="w-[88px] sm:w-28" rounded="sm" />
    <span class="min-w-0 flex-1">
      <span v-if="course?.title" class="block truncate text-xs leading-5 text-muted-foreground">{{ course.title }}</span>
      <strong class="block truncate text-sm leading-5">{{ item.title }}</strong>
      <span class="block truncate text-xs leading-5 text-muted-foreground">{{ kind }} · {{ staff.nameOf(item.reviewer_did) }} · {{ wait }}</span>
      <span v-if="item.delivery" class="block text-xs leading-5">{{ $t('instructor.workspace.delivery.' + item.delivery) }}</span>
      <span class="block text-xs font-medium leading-5 text-primary sm:hidden">{{ $t(item.reviewer_did ? 'instructor.workspace.open' : 'instructor.workspace.claim') }}</span>
    </span>
    <span class="hidden shrink-0 px-2 text-sm font-medium text-primary sm:block">{{ $t(item.reviewer_did ? 'instructor.workspace.open' : 'instructor.workspace.claim') }}</span>
  </RouterLink>
</template>

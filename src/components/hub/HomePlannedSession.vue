<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useSetting } from '@/composables/useSettings'
import { parsePlannedSessions } from '@/utils/plannedSessions'

const { locale } = useI18n()
const planned = useSetting<unknown>('tutoring.planned_sessions')
const now = ref(Date.now())
const plans = computed(() => parsePlannedSessions(planned.value))
const next = computed(() => plans.value?.find(plan => Date.parse(plan.when) + 60 * 60_000 > now.value))
const time = computed(() => new Intl.DateTimeFormat(locale.value, { dateStyle: 'medium', timeStyle: 'short' }))
let timer: ReturnType<typeof setInterval> | undefined
onMounted(() => { timer = setInterval(() => { now.value = Date.now() }, 60_000) })
onUnmounted(() => clearInterval(timer))
</script>

<template>
  <RouterLink
    v-if="next"
    to="/live?tab=upcoming"
    class="pressable mb-4 flex min-h-11 items-center justify-between gap-3 rounded-xl border border-border bg-card p-3"
    data-testid="home-planned-session"
  >
    <span class="min-w-0">
      <span class="block text-xs font-medium text-primary">{{ $t('nav.live.planned') }}</span>
      <span class="block truncate text-sm font-semibold">{{ next.title }}</span>
      <time class="block text-xs text-muted-foreground" :datetime="next.when">{{ time.format(new Date(next.when)) }}</time>
    </span>
    <svg aria-hidden="true" class="size-5 shrink-0 text-muted-foreground rtl:-scale-x-100" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="m9 5 7 7-7 7"/></svg>
  </RouterLink>
</template>

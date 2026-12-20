<script setup lang="ts">
/**
 * An application's messages, newest first, in the inbox's row style: stage
 * changes and the learner's own steps with an arrow, messages with a dot
 * (filled while unread). Known stages and steps are worded in the learner's
 * language; notices and round titles are shown as the employer wrote them.
 * A pending or confirmed withdrawal leads the list.
 */
import { useI18n } from 'vue-i18n'
import type { Application, HiringMessage } from '@/types'

const props = defineProps<{
  messages: HiringMessage[]
  application: Application
  org: string
  criteriaCount: number
}>()

const { t, te, locale } = useI18n()

function when(iso: string | null | undefined): string {
  if (!iso) return ''
  const at = new Date(iso)
  if (Number.isNaN(at.getTime())) return ''
  return new Intl.DateTimeFormat(locale.value, { dateStyle: 'medium', timeStyle: 'short' }).format(at)
}

const ARROW_KINDS = new Set(['milestone', 'stage_changed', 'closed'])

function title(m: HiringMessage): string {
  switch (m.kind) {
    case 'milestone':
      return m.code && te(`hiring.messages.steps.${m.code}`) ? t(`hiring.messages.steps.${m.code}`) : m.title
    case 'stage_changed':
      return t('hiring.messages.stageChanged', { stage: m.code && te(`hiring.messages.stages.${m.code}`) ? t(`hiring.messages.stages.${m.code}`) : m.title })
    // The employer's own heading for the notice, as written.
    case 'notice': return m.title || t('hiring.messages.notice')
    case 'interview_offered': return t('hiring.messages.interviewOffered')
    case 'feedback_sent': return t('hiring.messages.feedbackSent')
    case 'feedback_overdue': return t('hiring.messages.feedbackOverdue')
    case 'closed': return t('hiring.messages.closed')
    case 'no_show_reported': return t('hiring.messages.noShow', { org: props.org })
  }
  return m.title
}

function body(m: HiringMessage): string {
  switch (m.kind) {
    case 'interview_offered': return m.title || t('hiring.messages.interview')
    case 'feedback_sent': return t('hiring.messages.feedbackSentBody', { count: props.criteriaCount }, props.criteriaCount)
    case 'feedback_overdue': return t('hiring.messages.feedbackOverdueBody', { date: when(m.at) })
    case 'closed': return t('hiring.messages.closedBody', { org: props.org })
    case 'no_show_reported': return m.title
    default: return m.body
  }
}
</script>

<template>
  <section class="min-w-0 space-y-2">
    <slot name="header" />
    <ul class="divide-y divide-border rounded-lg border border-border bg-card" data-testid="hiring-timeline">
      <li v-if="application.state === 'withdraw_pending' || application.state === 'withdrawn'" class="flex items-start gap-3 px-3 py-3 md:px-4">
        <span class="mt-2 ms-1.5 me-1.5 h-2 w-2 shrink-0 rounded-full" :class="application.state === 'withdrawn' ? 'bg-primary' : 'bg-border'" aria-hidden="true" />
        <span class="min-w-0 flex-1">
          <span class="block text-sm font-medium text-foreground">{{ application.state === 'withdrawn' ? t('applications.page.withdrawnEvent') : t('applications.page.withdrawalSent') }}</span>
          <span class="mt-0.5 block text-sm text-muted-foreground">{{ application.state === 'withdrawn' ? t('applications.page.confirmed', { org }) : t('applications.page.waiting', { org }) }}</span>
          <span class="mt-1 block text-xs text-muted-foreground">{{ when(application.state === 'withdrawn' ? application.withdrawn_at : application.withdraw_requested_at) }}</span>
        </span>
      </li>
      <li v-for="m in messages" :key="m.id" class="flex items-start gap-3 px-3 py-3 md:px-4" :data-kind="m.kind">
        <span v-if="ARROW_KINDS.has(m.kind)" class="mt-0.5 flex h-5 w-5 shrink-0 items-center justify-center rounded-full bg-muted text-muted-foreground" aria-hidden="true">
          <svg class="h-3 w-3 rtl:-scale-x-100" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.5"><path stroke-linecap="round" stroke-linejoin="round" d="M13 7l5 5-5 5M6 12h12" /></svg>
        </span>
        <span v-else class="mt-2 ms-1.5 me-1.5 h-2 w-2 shrink-0 rounded-full" :class="m.read_at ? 'bg-border' : 'bg-primary'" aria-hidden="true" />
        <span class="min-w-0 flex-1">
          <span class="block text-sm font-medium text-foreground" dir="auto">{{ title(m) }}</span>
          <span v-if="body(m)" class="mt-0.5 block text-sm text-muted-foreground" dir="auto">{{ body(m) }}</span>
          <span class="mt-1 block text-xs text-muted-foreground">{{ when(m.at) }}</span>
        </span>
      </li>
      <li v-if="!messages.length && application.state !== 'withdraw_pending' && application.state !== 'withdrawn'" class="px-3 py-3 text-sm text-muted-foreground md:px-4">
        {{ t('applications.page.noEvents') }}
      </li>
    </ul>
  </section>
</template>

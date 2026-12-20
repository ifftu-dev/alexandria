<script setup lang="ts">
/**
 * The next interview the candidate accepted, as one row: the organisation,
 * the role, its time and a countdown ("Opens in 2 h"). An interview held in
 * Alexandria offers "Join interview" once its room is open (from 15 minutes
 * before), which opens its lobby. One held elsewhere offers its meeting link.
 *
 * Shared by the Interviews page's hero and the Home card.
 */
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { AppButton } from '@/components/ui'
import OrgMark from './OrgMark.vue'
import { canJoin, countdown, heldInAlexandria, slotWords } from '@/utils/candidateInterviews'
import type { HiringRecord } from '@/types'

const props = defineProps<{ record: HiringRecord; now: number; compact?: boolean }>()

const { t, locale } = useI18n()
const router = useRouter()

const open = computed(() => canJoin(props.record, props.now))
const left = computed(() => {
  const c = countdown(props.record, props.now)
  switch (c.unit) {
    case 'open': return t('interviews.candidate.next.openNow')
    case 'minutes': return t('interviews.candidate.next.opensInMinutes', { count: c.count })
    case 'hours': return t('interviews.candidate.next.opensInHours', { count: c.count })
    default: return t('interviews.candidate.next.opensInDays', { count: c.count })
  }
})
const meetingLink = computed(() => (heldInAlexandria(props.record) ? null : props.record.meeting_url))

function join() {
  void router.push({ path: `/interview-room/${props.record.id}`, query: { cloud: props.record.directory_url } })
}
</script>

<template>
  <div class="flex flex-col gap-3 sm:flex-row sm:items-center sm:gap-4" data-testid="next-interview-row">
    <div class="flex min-w-0 flex-1 items-center gap-3">
      <OrgMark :name="record.organization" :size="compact ? 'sm' : 'md'" />
      <div class="min-w-0">
        <p class="truncate text-sm text-muted-foreground">{{ record.organization }}</p>
        <p class="truncate font-semibold text-foreground" :class="compact ? 'text-base' : 'text-lg'">{{ record.role_label }}</p>
        <p class="text-sm text-muted-foreground">
          <span>{{ slotWords(record.chosen_slot!, locale) }}</span>
          <span aria-hidden="true"> · </span>
          <span class="font-medium" :class="open ? 'text-success-text' : 'text-foreground'" data-testid="next-countdown">{{ left }}</span>
        </p>
      </div>
    </div>
    <AppButton v-if="open" class="min-h-11 w-full shrink-0 sm:w-auto" @click="join">
      {{ t('interviews.candidate.next.join') }}
    </AppButton>
    <a
      v-else-if="meetingLink"
      :href="meetingLink"
      target="_blank"
      rel="noopener"
      class="btn btn-outline min-h-11 w-full shrink-0 sm:w-auto"
    >{{ t('interviews.candidate.next.meetingLink') }}</a>
  </div>
</template>

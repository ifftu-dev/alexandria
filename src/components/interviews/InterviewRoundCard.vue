<script setup lang="ts">
// An application's interview rounds, for the application page: when each
// one is, opening its room, saving it to a calendar and changing its time.
// The application page places this; it reads the rounds itself.
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import type { InterviewSchedule, ScheduleRound } from '@/types'
import { AppButton } from '@/components/ui'
import InterviewSlotsSheet from '@/components/interviews/InterviewSlotsSheet.vue'
import { useInterviewBooking } from '@/composables/useInterviewBooking'
import { errorMessage } from '@/utils/errorMessage'
import { bookedSlot, interviewRoomRoute, slotLong } from '@/utils/interviewBooking'

const props = defineProps<{ applicationId: string }>()

const { t, locale } = useI18n()
const router = useRouter()
const booking = useInterviewBooking()
const schedule = ref<InterviewSchedule | null>(null)
const error = ref<string | null>(null)
const saved = ref<string | null>(null)
const sheetFor = ref<ScheduleRound | null>(null)

const rounds = computed(() => schedule.value?.rounds.filter(round => round.status !== 'cancelled') ?? [])

async function load() {
  error.value = null
  try {
    schedule.value = await booking.schedule(props.applicationId)
    // An open sheet follows the round's latest revision.
    if (sheetFor.value) sheetFor.value = schedule.value.rounds.find(round => round.round_id === sheetFor.value?.round_id) ?? null
  } catch (cause) {
    error.value = errorMessage(cause)
  }
}
onMounted(load)

function when(round: ScheduleRound) {
  const slot = bookedSlot(round)
  if (!slot) return ''
  return slotLong(slot, locale.value)
}

function openRoom(round: ScheduleRound) {
  if (!schedule.value || !round.interview_id) return
  void router.push(interviewRoomRoute(schedule.value.cloud_origin, round.interview_id, { applicationId: props.applicationId, roundId: round.round_id }))
}

async function addToCalendar(round: ScheduleRound) {
  saved.value = null
  try {
    await booking.saveToCalendar(props.applicationId, round.round_id,
      t('interviewBooking.card.icsSummary', { round: round.title || t('interviewBooking.card.untitled'), organisation: schedule.value?.organisation ?? '' }),
      t('interviewBooking.card.icsDescription'))
    saved.value = round.round_id
  } catch (cause) {
    error.value = errorMessage(cause)
  }
}
</script>

<template>
  <section v-for="round in rounds" :key="round.round_id" class="card space-y-3 p-4" data-testid="interview-round">
    <div class="flex items-start gap-3">
      <span class="flex h-10 w-10 shrink-0 items-center justify-center rounded-lg bg-primary/10 text-primary" aria-hidden="true">
        <svg class="h-5 w-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><path stroke-linecap="round" stroke-linejoin="round" d="M15 10l4.553-2.276A1 1 0 0121 8.618v6.764a1 1 0 01-1.447.894L15 14M5 18h8a2 2 0 002-2V8a2 2 0 00-2-2H5a2 2 0 00-2 2v8a2 2 0 002 2z" /></svg>
      </span>
      <div class="min-w-0">
        <p class="text-sm font-semibold text-foreground">{{ round.title || $t('interviewBooking.card.untitled') }}</p>
        <p class="text-xs text-muted-foreground">
          <template v-if="round.status === 'booked' || round.status === 'completed'">{{ when(round) }}</template>
          <template v-else-if="round.status === 'alternatives'">{{ $t('interviewBooking.card.alternatives') }}</template>
          <template v-else>{{ $t('interviewBooking.card.offered', { minutes: round.duration_minutes }) }}</template>
        </p>
      </div>
    </div>
    <template v-if="round.status === 'booked'">
      <AppButton class="max-md:min-h-11 w-full" :disabled="!round.interview_id" data-testid="open-room" @click="openRoom(round)">{{ $t('interviewBooking.card.openRoom') }}</AppButton>
      <p v-if="!round.interview_id" class="text-xs text-muted-foreground">{{ $t('interviewBooking.card.noRoomYet') }}</p>
      <div class="grid grid-cols-2 gap-2">
        <AppButton class="max-md:min-h-11" size="sm" variant="outline" data-testid="add-to-calendar" @click="addToCalendar(round)">{{ $t('interviewBooking.card.addToCalendar') }}</AppButton>
        <AppButton class="max-md:min-h-11" size="sm" variant="outline" data-testid="change-time" @click="sheetFor = round">{{ $t('interviewBooking.card.changeTime') }}</AppButton>
      </div>
      <p v-if="saved === round.round_id" class="text-xs text-muted-foreground" role="status">{{ $t('interviewBooking.card.saved') }}</p>
    </template>
    <AppButton v-else-if="round.status === 'offered' || round.status === 'alternatives'" class="max-md:min-h-11 w-full" :variant="round.status === 'offered' ? 'primary' : 'outline'"
      data-testid="choose-time" @click="sheetFor = round">{{ $t('interviewBooking.card.chooseTime') }}</AppButton>
  </section>
  <p v-if="error" class="text-sm text-muted-foreground" role="status">{{ error }}</p>
  <InterviewSlotsSheet v-if="sheetFor" :open="!!sheetFor" :application-id="applicationId" :round="sheetFor" @close="sheetFor = null" @changed="load" />
</template>

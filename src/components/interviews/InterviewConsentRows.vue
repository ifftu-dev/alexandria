<script setup lang="ts">
// One row per interview participant with each of their choices as answered,
// declined or not answered yet. A host sees status only: the only control is
// for this device's own seat, plus a hand-over for someone with no device of
// their own in the call (a local, in-person interview).
import { useI18n } from 'vue-i18n'
import type { InterviewParticipant } from '@/types'
import { choiceState, choicesFor } from '@/utils/interviewConsent'

const props = defineProps<{
  participants: readonly InterviewParticipant[]
  panelSeat: boolean
  sentinelEnabled: boolean
  /** This device's own seat; its row offers the person's own choices. */
  ownId: string | null
}>()
defineEmits<{ own: [InterviewParticipant]; handOver: [InterviewParticipant] }>()
const { t } = useI18n()

function initials(name: string) {
  return name.split(/\s+/).map(part => part[0]).filter(Boolean).slice(0, 2).join('').toUpperCase()
}
/** Where this person's choices were given, or will be. */
function source(person: InterviewParticipant) {
  const here = person.id === props.ownId || handsOver(person)
  if (person.consented_at) return t(person.consent_source === 'own_device' && !here ? 'interviews.consent.choseOnTheirDevice' : 'interviews.consent.choseHere')
  return t(here ? 'interviews.consent.onThisDevice' : 'interviews.consent.onTheirDevice')
}
/** Someone with no device in the call answers on this one. */
function handsOver(person: InterviewParticipant) {
  return !props.panelSeat && person.id !== props.ownId && !person.peer_id
}
</script>

<template>
  <ul class="divide-y divide-border">
    <li v-for="person in participants" :key="person.id" data-testid="consent-row" class="py-2.5">
      <div class="flex items-start gap-3">
        <span aria-hidden="true" class="grid size-10 shrink-0 place-items-center rounded-full bg-primary/10 text-sm font-semibold text-primary-text">{{ initials(person.display_name) }}</span>
        <div class="min-w-0 flex-1">
          <p class="truncate text-sm font-semibold text-foreground">
            {{ person.display_name }}<span v-if="person.id === ownId" class="font-normal text-muted-foreground"> · {{ $t('interviews.live.you') }}</span>
          </p>
          <p class="text-xs text-muted-foreground">
            {{ $t('interviews.shell.role.' + person.role) }} ·
            {{ source(person) }}
          </p>
          <ul class="mt-1.5 flex flex-wrap gap-1.5 text-xs">
            <li v-for="choice in choicesFor(person, { panelSeat, sentinelEnabled })" :key="choice"
              class="rounded-full border px-2 py-0.5"
              :class="{
                'border-success/40 text-success-text': choiceState(person, choice) === 'on',
                'border-border text-muted-foreground': choiceState(person, choice) === 'declined',
                'border-dashed border-warning/60 text-warning-text': choiceState(person, choice) === 'unanswered',
              }">
              {{ $t('interviews.consent.choice.' + choice) }}: {{ $t('interviews.consent.state.' + choiceState(person, choice)) }}
            </li>
          </ul>
        </div>
        <button v-if="person.id === ownId" type="button" class="min-h-11 shrink-0 rounded-lg border border-border px-3 text-sm font-medium text-foreground hover:bg-muted"
          data-testid="consent-own" @click="$emit('own', person)">
          {{ person.consented_at ? $t('interviews.consent.change') : $t('interviews.consent.chooseOwn') }}
        </button>
        <button v-else-if="handsOver(person)" type="button" class="min-h-11 shrink-0 rounded-lg border border-border px-3 text-sm font-medium text-foreground hover:bg-muted"
          data-testid="consent-hand-over" @click="$emit('handOver', person)">
          {{ $t('interviews.consent.handOver') }}
        </button>
      </div>
    </li>
  </ul>
</template>

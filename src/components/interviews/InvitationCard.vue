<script setup lang="ts">
/**
 * One interview invitation, answered from the candidate's Interviews page.
 *
 * The proposed times are a visible radio list, so they can be compared at a
 * glance. Accept needs one of them. "None of these work" is a decline that
 * carries the `no_time_works` reason and a note saying which times would
 * work: the note is required, since without it the organisation knows only
 * that it was turned down. Decline is a plain decline.
 *
 * Once answered, the card says what was sent in words ("You accepted Tuesday
 * 9 Dec, 14:00", "You asked for other times"), never the stored status.
 *
 * A sender whose domain does not vouch for it is still shown, but nothing on
 * its card can be answered (the backend refuses anyway).
 */
import { computed, ref, type DeepReadonly } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, AppTextarea } from '@/components/ui'
import OrgBadge from '@/components/organisations/OrgBadge.vue'
import { answerWords, slotWords, type InvitationAnswer } from '@/utils/candidateInterviews'
import type { HiringRecord, OrgInterview } from '@/types'

const props = defineProps<{
  invitation: DeepReadonly<OrgInterview>
  /** The answer this device sent, once it has one. */
  answer?: DeepReadonly<HiringRecord> | null
  busy?: boolean
  error?: string
  /** Opened from a notification: drawn as the one to look at. */
  highlighted?: boolean
}>()

const emit = defineEmits<{ respond: [answer: InvitationAnswer] }>()

const { t, locale } = useI18n()

const chosen = ref<number | null>(null)
const note = ref('')
/** "None of these work" is open: the note becomes required and is the only way on. */
const askingForOtherTimes = ref(false)
const otherTimes = ref('')

const invite = computed(() => props.invitation.invite)
const locked = computed(() => !props.invitation.org.verified || !!props.busy)
const groupName = computed(() => `invitation-${invite.value.id}`)

const answered = computed(() => {
  if (!props.answer) return null
  const words = answerWords(props.answer)
  return words.key === 'accepted'
    ? t('interviews.candidate.answered.accepted', { when: slotWords(words.slot, locale.value) })
    : t(`interviews.candidate.answered.${words.key}`)
})

function modeLabel(mode: string): string {
  switch (mode) {
    case 'call': return t('interviews.candidate.mode.call')
    case 'in_person': return t('interviews.candidate.mode.inPerson')
    case 'alexandria': return t('interviews.candidate.mode.alexandria')
    default: return t('interviews.candidate.mode.video')
  }
}

function when(unix: number): string {
  return new Intl.DateTimeFormat(locale.value, { dateStyle: 'medium', timeStyle: 'short' }).format(new Date(unix * 1000))
}

function accept() {
  if (locked.value || chosen.value === null) return
  emit('respond', { decision: 'accept', chosenSlot: chosen.value, note: note.value.trim() || null, declineReason: null })
}

function decline() {
  if (locked.value) return
  emit('respond', { decision: 'decline', chosenSlot: null, note: note.value.trim() || null, declineReason: null })
}

function sendOtherTimes() {
  const text = otherTimes.value.trim()
  if (locked.value || !text) return
  emit('respond', { decision: 'decline', chosenSlot: null, note: text, declineReason: 'no_time_works' })
}
</script>

<template>
  <article
    class="space-y-4 rounded-xl border bg-card p-4 sm:p-5"
    :class="highlighted ? 'border-primary ring-2 ring-primary/30' : 'border-border'"
    data-testid="invitation-card"
    :data-invite="invite.id"
  >
    <header class="flex flex-wrap items-start justify-between gap-2">
      <OrgBadge :org="invitation.org" />
      <span class="shrink-0 rounded-full bg-muted px-2 py-0.5 text-xs text-muted-foreground">{{ modeLabel(invite.mode) }}</span>
    </header>

    <div class="space-y-1">
      <h3 class="text-base font-semibold text-foreground">{{ invite.role_label }}</h3>
      <p v-if="invite.message" class="whitespace-pre-wrap text-sm text-foreground">{{ invite.message }}</p>
      <p class="text-xs text-muted-foreground">
        <span>{{ t('interviews.candidate.invitation.where') }}: </span>
        <span v-if="invite.mode === 'alexandria'">{{ t('interviews.candidate.mode.alexandria') }}</span>
        <a
          v-else-if="invite.meeting_url"
          :href="invite.meeting_url"
          target="_blank"
          rel="noopener"
          class="break-all text-primary underline"
        >{{ invite.meeting_url }}</a>
        <span v-else>{{ t('interviews.candidate.invitation.toBeArranged') }}</span>
        <span v-if="invite.run_id"> · {{ t('interviews.candidate.invitation.followsRun') }}</span>
      </p>
      <p v-if="invite.integrity_check" class="text-xs text-muted-foreground" data-testid="invite-integrity">
        {{ t('interviews.candidate.invitation.integrityAsked') }}
      </p>
    </div>

    <p v-if="answered" role="status" class="rounded-lg bg-muted/60 px-3 py-2 text-sm font-medium text-foreground" data-testid="invitation-answered">
      {{ answered }}
    </p>

    <template v-else>
      <fieldset class="space-y-2" :disabled="locked || askingForOtherTimes">
        <legend class="mb-2 text-xs font-medium text-muted-foreground">{{ t('interviews.candidate.invitation.times') }}</legend>
        <div role="radiogroup" :aria-label="t('interviews.candidate.invitation.times')" class="grid gap-2 sm:grid-cols-2 xl:grid-cols-3">
          <label
            v-for="slot in invite.proposed_slots"
            :key="slot"
            class="slot-option flex min-h-11 cursor-pointer items-center gap-3 rounded-lg border px-3 py-2 text-sm text-foreground transition-colors duration-(--duration-fast)"
            :class="chosen === slot ? 'border-primary bg-primary/5' : 'border-border hover:bg-muted/50'"
          >
            <input
              v-model="chosen"
              type="radio"
              class="h-4 w-4 shrink-0 accent-[var(--app-primary)]"
              :name="groupName"
              :value="slot"
            >
            <span class="min-w-0">{{ slotWords(slot, locale) }}</span>
          </label>
        </div>
      </fieldset>

      <div v-if="askingForOtherTimes" class="space-y-2 rounded-lg border border-border bg-muted/30 p-3" data-testid="other-times">
        <AppTextarea
          v-model="otherTimes"
          :label="t('interviews.candidate.invitation.otherTimesNote')"
          :maxlength="2000"
          :rows="3"
          :disabled="locked"
          required
        />
        <p class="text-xs text-muted-foreground">
          {{ otherTimes.trim() ? t('interviews.candidate.invitation.otherTimesHint') : t('interviews.candidate.invitation.otherTimesRequired') }}
        </p>
        <div class="flex flex-wrap gap-2">
          <AppButton class="min-h-11" :disabled="locked || !otherTimes.trim()" :loading="busy" @click="sendOtherTimes">
            {{ t('interviews.candidate.invitation.send') }}
          </AppButton>
          <AppButton class="min-h-11" variant="ghost" :disabled="!!busy" @click="askingForOtherTimes = false">
            {{ t('interviews.candidate.invitation.cancel') }}
          </AppButton>
        </div>
      </div>

      <template v-else>
        <AppTextarea
          v-model="note"
          :label="t('interviews.candidate.invitation.note')"
          :maxlength="2000"
          :rows="2"
          :disabled="locked"
        />
        <div class="flex flex-wrap gap-2">
          <AppButton class="min-h-11" :disabled="locked || chosen === null" :loading="busy" @click="accept">
            {{ t('interviews.candidate.invitation.accept') }}
          </AppButton>
          <AppButton class="min-h-11" variant="outline" :disabled="locked" @click="askingForOtherTimes = true">
            {{ t('interviews.candidate.invitation.noneWork') }}
          </AppButton>
          <AppButton class="min-h-11" variant="ghost" :disabled="locked" @click="decline">
            {{ t('interviews.candidate.invitation.decline') }}
          </AppButton>
        </div>
      </template>

      <p class="text-xs text-muted-foreground">{{ t('interviews.candidate.invitation.expires', { when: when(invite.expires_at) }) }}</p>
    </template>

    <p v-if="error" role="alert" class="text-sm text-destructive">{{ error }}</p>
  </article>
</template>

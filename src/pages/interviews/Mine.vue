<script setup lang="ts">
/**
 * The candidate's Interviews page (`/my-interviews`).
 *
 * Everything hiring asks of the person in one place, in the order it needs
 * them: the next interview they accepted (with its countdown and Join), the
 * invitations waiting for an answer, offers, the organisation panel seats
 * held on this device, then the answers already sent. It needs no Instructor
 * mode: anyone can be invited to an interview or sit on a panel.
 *
 * A notification about an invitation opens this page with `?invite=<id>`,
 * and that card is drawn as the one to look at and scrolled to; `?offer=<id>`
 * does the same for an offer.
 */
import { computed, nextTick, onMounted, onUnmounted, ref, type DeepReadonly } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { AppButton, EmptyState } from '@/components/ui'
import InvitationCard from '@/components/interviews/InvitationCard.vue'
import NextInterview from '@/components/interviews/NextInterview.vue'
import OfferCard from '@/components/interviews/OfferCard.vue'
import OrgMark from '@/components/interviews/OrgMark.vue'
import { useCandidateInterviews } from '@/composables/useCandidateInterviews'
import { answerWords, slotWords, type InvitationAnswer } from '@/utils/candidateInterviews'
import { failureWords } from '@/utils/outboundRefusal'
import type { HeldPanelSeat, HiringRecord, OrgInterview, OrgOffer } from '@/types'

const { t, locale } = useI18n()
const route = useRoute()
const router = useRouter()
const hiring = useCandidateInterviews()
const { invitations, offers, history, seats, problems, loading, loaded, now, upcoming, next } = hiring

const busy = ref('')
const errors = ref<Record<string, string>>({})
let clock: ReturnType<typeof setInterval> | undefined

const highlightInvite = computed(() => (typeof route.query.invite === 'string' ? route.query.invite : null))
const highlightOffer = computed(() => (typeof route.query.offer === 'string' ? route.query.offer : null))

/** Accepted interviews after the hero. */
const later = computed(() => upcoming.value.slice(1))
const nothing = computed(() =>
  loaded.value && !next.value && !invitations.value.length && !offers.value.length && !seats.value.length && !history.value.length,
)
const firstLoad = computed(() => loading.value && !loaded.value)

function answerText(record: DeepReadonly<HiringRecord>): string {
  const words = answerWords(record)
  return words.key === 'accepted'
    ? t('interviews.candidate.answered.accepted', { when: slotWords(words.slot, locale.value) })
    : t(`interviews.candidate.answered.${words.key}`)
}

function whenIso(iso: string): string {
  const parsed = new Date(iso)
  if (Number.isNaN(parsed.getTime())) return iso
  return new Intl.DateTimeFormat(locale.value, { dateStyle: 'medium', timeStyle: 'short' }).format(parsed)
}

async function answerInvitation(item: DeepReadonly<OrgInterview>, answer: InvitationAnswer) {
  const key = `invite:${item.invite.id}`
  if (busy.value) return
  busy.value = key
  errors.value = { ...errors.value, [key]: '' }
  try {
    await hiring.answerInvitation(item, answer)
  } catch (e) {
    errors.value = { ...errors.value, [key]: failureWords(e, t) }
  } finally {
    busy.value = ''
  }
}

async function answerOffer(item: DeepReadonly<OrgOffer>, decision: 'accept' | 'decline', note: string | null) {
  const key = `offer:${item.offer.id}`
  if (busy.value) return
  busy.value = key
  errors.value = { ...errors.value, [key]: '' }
  try {
    await hiring.answerOffer(item, decision, note)
  } catch (e) {
    errors.value = { ...errors.value, [key]: failureWords(e, t) }
  } finally {
    busy.value = ''
  }
}

function openSeat(seat: DeepReadonly<HeldPanelSeat>) {
  void router.push(`/panel/${seat.session_id}`)
}

async function revealHighlighted() {
  await nextTick()
  const [attribute, id] = highlightInvite.value
    ? ['data-invite', highlightInvite.value]
    : highlightOffer.value ? ['data-offer', highlightOffer.value] : [null, null]
  if (!attribute) return
  const target = [...document.querySelectorAll<HTMLElement>(`[${attribute}]`)].find((el) => el.getAttribute(attribute) === id)
  target?.scrollIntoView?.({ block: 'center' })
}

onMounted(async () => {
  clock = setInterval(() => hiring.tick(), 30_000)
  await hiring.refresh()
  void revealHighlighted()
})
onUnmounted(() => {
  if (clock) clearInterval(clock)
})
</script>

<template>
  <div class="w-full space-y-8">
    <header class="flex items-start justify-between gap-4">
      <div class="min-w-0">
        <h1 class="page-title">{{ t('interviews.candidate.title') }}</h1>
        <p class="mt-2 hidden text-muted-foreground sm:block">{{ t('interviews.candidate.subtitle') }}</p>
      </div>
      <AppButton variant="outline" class="min-h-11 shrink-0" :disabled="loading" @click="hiring.refresh()">
        {{ loading ? t('interviews.candidate.checking') : t('interviews.candidate.refresh') }}
      </AppButton>
    </header>

    <div v-if="firstLoad" role="status" :aria-label="t('interviews.candidate.loading')" class="space-y-4">
      <div class="h-28 w-full animate-pulse rounded-xl bg-muted-foreground/8" />
      <div class="h-48 w-full animate-pulse rounded-xl bg-muted-foreground/8" />
    </div>

    <!-- The next interview: what the person most needs, first. -->
    <section
      v-if="next"
      class="rounded-2xl border border-primary/30 bg-primary/5 p-4 sm:p-5"
      :aria-label="t('interviews.candidate.next.label')"
      data-testid="next-interview"
    >
      <p class="mb-3 text-xs font-semibold uppercase tracking-wide text-primary">{{ t('interviews.candidate.next.label') }}</p>
      <NextInterview :record="next" :now="now" />
      <div v-if="later.length" class="mt-4 space-y-3 border-t border-primary/20 pt-4">
        <p class="text-xs font-medium text-muted-foreground">{{ t('interviews.candidate.next.more') }}</p>
        <NextInterview v-for="record in later" :key="record.id" :record="record" :now="now" compact />
      </div>
    </section>

    <section v-if="invitations.length" class="space-y-3" data-testid="invitations">
      <h2 class="text-lg font-semibold text-foreground">{{ t('interviews.candidate.sections.invitations') }}</h2>
      <InvitationCard
        v-for="item in invitations"
        :key="item.invite.id"
        :invitation="item"
        :busy="busy === `invite:${item.invite.id}`"
        :error="errors[`invite:${item.invite.id}`]"
        :highlighted="highlightInvite === item.invite.id"
        @respond="(answer) => answerInvitation(item, answer)"
      />
    </section>

    <section v-if="offers.length" class="space-y-3" data-testid="offers">
      <h2 class="text-lg font-semibold text-foreground">{{ t('interviews.candidate.sections.offers') }}</h2>
      <OfferCard
        v-for="item in offers"
        :key="item.offer.id"
        :data-offer="item.offer.id"
        :offer="item"
        :busy="busy === `offer:${item.offer.id}`"
        :error="errors[`offer:${item.offer.id}`]"
        :highlighted="highlightOffer === item.offer.id"
        @respond="(decision, note) => answerOffer(item, decision, note)"
      />
    </section>

    <section v-if="seats.length" class="space-y-3" data-testid="panel-seats">
      <h2 class="text-lg font-semibold text-foreground">{{ t('interviews.candidate.sections.seats') }}</h2>
      <ul class="divide-y divide-border overflow-hidden rounded-xl border border-border bg-card">
        <li v-for="seat in seats" :key="seat.session_id" class="flex items-center gap-3 p-3 sm:p-4" data-testid="panel-seat">
          <OrgMark :name="seat.organization" size="sm" />
          <div class="min-w-0 flex-1">
            <p class="truncate text-sm font-medium text-foreground">{{ seat.organization }}</p>
            <p class="truncate text-sm text-muted-foreground">{{ seat.title }}</p>
            <p class="text-xs text-muted-foreground">
              {{ t(`interviews.candidate.seat.status.${seat.status}`) }}
              <template v-if="seat.scorecard_sent_at"> · {{ t('interviews.candidate.seat.scorecardSent', { when: whenIso(seat.scorecard_sent_at) }) }}</template>
            </p>
          </div>
          <AppButton variant="outline" class="min-h-11 shrink-0" @click="openSeat(seat)">
            {{ t('interviews.candidate.seat.open') }}
          </AppButton>
        </li>
      </ul>
    </section>

    <section v-if="history.length" class="space-y-3" data-testid="history">
      <h2 class="text-lg font-semibold text-foreground">{{ t('interviews.candidate.sections.history') }}</h2>
      <ul class="divide-y divide-border overflow-hidden rounded-xl border border-border bg-card">
        <li
          v-for="record in history"
          :key="`${record.kind}:${record.id}`"
          class="flex items-start gap-3 p-3 sm:p-4"
          :class="highlightInvite === record.id ? 'bg-primary/5' : ''"
          data-testid="history-row"
        >
          <OrgMark :name="record.organization" size="sm" />
          <div class="min-w-0 flex-1">
            <p class="truncate text-sm font-medium text-foreground">
              {{ record.organization }} · {{ record.role_label }}
            </p>
            <p class="text-sm text-foreground">{{ answerText(record) }}</p>
            <p class="text-xs text-muted-foreground">
              {{ t(`interviews.candidate.kind.${record.kind}`) }} · {{ t('interviews.candidate.answered.answeredOn', { when: whenIso(record.responded_at) }) }}
            </p>
          </div>
        </li>
      </ul>
    </section>

    <EmptyState
      illustration="calendar"
      v-if="nothing"
      data-testid="interviews-empty"
      :title="t('interviews.candidate.empty.title')"
      :description="t('interviews.candidate.empty.description')"
    />

    <div v-if="problems.length" class="space-y-1" data-testid="interview-problems">
      <h2 class="text-sm font-medium text-foreground">{{ t('interviews.candidate.problems') }}</h2>
      <p v-for="p in problems" :key="p" role="alert" class="break-words text-sm text-muted-foreground">{{ p }}</p>
    </div>
  </div>
</template>

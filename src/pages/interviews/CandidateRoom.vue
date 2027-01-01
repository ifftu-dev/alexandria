<script setup lang="ts">
// The candidate's door into an interview held in Alexandria. The panel opens
// the room; until then this waits, asking Cloud (with the learner's own proof)
// every few seconds. Joining hands off to the ordinary live room.
//
// The candidate makes their own choices here, before joining: whether the
// panel may keep a transcript of what they say and, when the organisation
// asked for it, whether to run the integrity check. Once in the call this
// device sends those choices to the panel; nobody else answers for them.
// After the call they come back here and see exactly what was shared.
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import type { HiringRecord } from '@/types'
import { usePanel } from '@/composables/usePanel'
import { useTutoringRoom } from '@/composables/useTutoringRoom'
import { useCallDevices } from '@/composables/useCallDevices'
import InterviewLobby from '@/components/interviews/InterviewLobby.vue'
import { useInterviewCheck, type SentIntegrityReport } from '@/composables/useInterviewCheck'
import { useCandidateChoices } from '@/composables/useCandidateChoices'
import { AppAlert, AppButton } from '@/components/ui'
import InterviewAgenda from '@/components/interviews/InterviewAgenda.vue'
import InterviewSlotsSheet from '@/components/interviews/InterviewSlotsSheet.vue'
import { useInterviewBooking } from '@/composables/useInterviewBooking'
import { errorMessage } from '@/utils/errorMessage'
import { failureWords } from '@/utils/outboundRefusal'
import { bookedSlot } from '@/utils/interviewBooking'
import { savedTranscriptChoice, saveTranscriptChoice } from '@/utils/transcriptChoice'
import type { InterviewAgenda as Agenda, InterviewRoundLink, InterviewSchedule } from '@/types'

const POLL_MS = 5000

const route = useRoute()
const { t } = useI18n()
const router = useRouter()
const panelApi = usePanel()
const { invoke } = useLocalApi()
const invitations = ref<HiringRecord[]>([])
const tutoring = useTutoringRoom()
const lobby = ref<InstanceType<typeof InterviewLobby> | null>(null)
const media = ref({ camera: true, microphone: true })
const autoJoin = ref(false)
let active = true
let checking = false
const callDevices = useCallDevices()
const deviceChoice = callDevices.choice
const interviewCheck = useInterviewCheck()
const candidateChoices = useCandidateChoices()

const interviewId = computed(() => String(route.params.id))
const cloud = ref(String(route.query.cloud ?? ''))
const ticket = ref<string | null>(null)
const checkAsked = ref(false)
const error = ref<string | null>(null)
const joining = ref(false)
/** `run`, `skip`, or no answer yet. Nothing is preselected. */
const checkChoice = ref<'run' | 'skip' | null>(null)
const checkCamera = ref(false)
const checkMicrophone = ref(false)
/** Transcribe what the candidate says. Off until ticked; kept on this device. */
const allowTranscript = ref(savedTranscriptChoice(String(route.params.id)))
const shared = ref<SentIntegrityReport[]>([])
const retrying = ref(false)
let timer: number | null = null

// The application round that holds this call, when the learner applied from
// this device: its agenda and its booking. Joining from the application page
// names it; otherwise it is looked up among the learner's applications.
const booking = useInterviewBooking()
const roundLink = ref<InterviewRoundLink | null>(null)
const agenda = ref<Agenda | null>(null)
const agendaLoading = ref(false)
const agendaFailed = ref(false)
const schedule = ref<InterviewSchedule | null>(null)
const changingTime = ref(false)
const calendarSaved = ref(false)
const bookedRound = computed(() => schedule.value?.rounds.find(round => round.round_id === roundLink.value?.round_id) ?? null)

/** A day after the booked interview's end, when the booking is known. */
function choiceUntil(): number | null {
  const round = bookedRound.value
  const slot = round?.slots.find(s => s.slot_id === round.booked_slot_id)
  if (!slot) return null
  const end = Date.parse(slot.ends_at)
  return Number.isFinite(end) ? end + 24 * 60 * 60 * 1000 : null
}

// The choice is kept with the application and the end of the interview, so it
// is cleared when either is over.
function keepTranscriptChoice() {
  saveTranscriptChoice(interviewId.value, allowTranscript.value, { application: roundLink.value?.application_id ?? null, until: choiceUntil() })
}
watch(allowTranscript, keepTranscriptChoice)
watch([roundLink, bookedRound], () => { if (allowTranscript.value) keepTranscriptChoice() })

async function findRound() {
  const application = route.query.application
  const round = route.query.round
  if (typeof application === 'string' && typeof round === 'string') {
    roundLink.value = { application_id: application, round_id: round }
  } else if (cloud.value) {
    roundLink.value = await booking.roundFor(cloud.value, interviewId.value).catch(() => null)
  }
  if (roundLink.value) await Promise.all([loadAgenda(), loadSchedule()])
}

async function loadAgenda() {
  if (!roundLink.value) return
  agendaLoading.value = true
  agendaFailed.value = false
  try { agenda.value = await booking.agenda(roundLink.value.application_id, roundLink.value.round_id) }
  catch { agendaFailed.value = true }
  finally { agendaLoading.value = false }
}

async function loadSchedule() {
  if (!roundLink.value) return
  schedule.value = await booking.schedule(roundLink.value.application_id).catch(() => schedule.value)
}

async function addToCalendar() {
  const round = bookedRound.value
  if (!round || !roundLink.value) return
  calendarSaved.value = false
  try {
    await booking.saveToCalendar(roundLink.value.application_id, round.round_id,
      t('interviewBooking.card.icsSummary', { round: round.title || t('interviewBooking.card.untitled'), organisation: schedule.value?.organisation ?? '' }),
      t('interviewBooking.card.icsDescription'))
    calendarSaved.value = true
  } catch (cause) {
    error.value = failureWords(cause, t)
  }
}

const invitation = computed(() => invitations.value.find(row =>
  row.kind === 'interview' && row.decision === 'accept' && row.id === interviewId.value && row.directory_url === cloud.value,
))
const needsChoice = computed(() => checkAsked.value && checkChoice.value === null)
const unsentHere = computed(() => interviewCheck.unsent.value?.interviewId === interviewId.value)

/** Sentinel's own learner-facing wording for a flag, keyed by its camelCase name. */
function flagKey(flag: string) {
  const camel = flag.replace(/_([a-z0-9])/g, (_, c: string) => c.toUpperCase())
  return `sentinel.flags.items.${camel}.description`
}

function minutes(r: SentIntegrityReport['report']) {
  return Math.max(0, Math.round((r.ended_at - r.started_at) / 60))
}

async function loadShared() {
  try {
    shared.value = await interviewCheck.sent(interviewId.value)
  } catch {
    shared.value = []
  }
}

async function check() {
  if (!active || checking || joining.value) return
  checking = true
  try {
    const room = await panelApi.candidateRoom(cloud.value, interviewId.value)
    if (!active) return
    error.value = null
    if (room.directoryUrl) cloud.value = room.directoryUrl
    ticket.value = room.ticket
    checkAsked.value = room.integrityCheck === true
    if (room.ticket && timer) {
      window.clearInterval(timer)
      timer = null
    }
  } catch (cause) {
    error.value = failureWords(cause, t)
  } finally {
    checking = false
  }
}

watch([autoJoin, ticket, needsChoice], () => {
  if (autoJoin.value && ticket.value && !needsChoice.value) void join(true)
})

async function join(automatic = false) {
  if (!active || joining.value || !ticket.value || needsChoice.value) return
  joining.value = true
  error.value = null
  let runCheck = false
  let joined = false
  let handedOff = false
  try {
    // Discovery and a cached ticket are prompts, never permission to join.
    const current = await panelApi.candidateRoom(cloud.value, interviewId.value)
    if (!active || (automatic && !autoJoin.value)) return
    if (current.directoryUrl) cloud.value = current.directoryUrl
    ticket.value = current.ticket
    checkAsked.value = current.integrityCheck === true
    if (!ticket.value) {
      if (!timer) timer = window.setInterval(() => void check(), POLL_MS)
      return
    }
    if (needsChoice.value) return
    lobby.value?.stop()
    runCheck = checkAsked.value && checkChoice.value === 'run'
    if (runCheck) {
      await interviewCheck.begin({
        interviewId: interviewId.value,
        cloud: cloud.value,
        camera: checkCamera.value,
        microphone: checkMicrophone.value,
      })
    }
    if (!active || (automatic && !autoJoin.value)) return
    const room = await tutoring.joinRoom(ticket.value, undefined, undefined, deviceChoice.camera, deviceChoice.mic, deviceChoice.speaker, {
      kind: 'interview_candidate',
      contextId: interviewId.value,
      media: { ...media.value },
    })
    joined = true
    if (!active) return
    // The panel records the candidate's choices only from this device.
    await candidateChoices.announce({
      transcript: allowTranscript.value,
      integrity: runCheck,
      camera: runCheck && checkCamera.value,
      voice: runCheck && checkMicrophone.value,
    }, current.openingId).catch(cause => console.warn('[interview] choices not sent', errorMessage(cause)))
    if (!active) return
    // Voice checks listen to the call's own microphone stream, so they start
    // once the call is up.
    if (runCheck) await interviewCheck.listen()
    if (!active) return
    const query = new URLSearchParams({ cloud: cloud.value })
    if (roundLink.value) {
      query.set('application', roundLink.value.application_id)
      query.set('round', roundLink.value.round_id)
    }
    const failure = await router.push(`/interview-call/${room.id}?${query}`)
    handedOff = !failure
  } catch (cause) {
    autoJoin.value = false
    ticket.value = null
    if (active && !timer) timer = window.setInterval(() => void check(), POLL_MS)
    error.value = failureWords(cause, t)
  } finally {
    try {
      if (!handedOff && joined) await tutoring.leaveRoom()
    } finally {
      joining.value = false
      if (!handedOff && runCheck) await interviewCheck.abandon()
    }
  }
}

async function retrySend() {
  retrying.value = true
  try {
    if (await interviewCheck.send()) await loadShared()
  } finally {
    retrying.value = false
  }
}

onMounted(async () => {
  void invoke<HiringRecord[]>('hiring_history').then(rows => { invitations.value = rows }).catch(() => undefined)
  await Promise.all([check(), loadShared()])
  // After the first room read, which may name the Cloud the link left out.
  void findRound()
  if (active && !ticket.value && !timer) timer = window.setInterval(() => void check(), POLL_MS)
})

onUnmounted(() => {
  active = false
  if (timer) window.clearInterval(timer)
})
</script>

<template>
  <div class="mx-auto w-full overflow-y-auto max-w-[1200px] space-y-5 p-4 pb-28 sm:p-6">
    <InterviewLobby ref="lobby" v-model:media="media" :devices="callDevices.devices.value" :choice="deviceChoice" :refresh-devices="callDevices.refresh" :busy="joining"
      @device-change="value => Object.assign(deviceChoice, value)" @audio-only="join()">
      <template #details>
        <h1 class="text-xl font-semibold text-foreground">
          {{ invitation ? $t('tutoring.lobby.roleAtOrg', { role: invitation.role_label, org: invitation.organization }) : $t('tutoring.interviewRoom.eyebrow') }}
        </h1>
        <p v-if="invitation?.chosen_slot" class="text-sm">{{ new Date(invitation.chosen_slot * 1000).toLocaleString() }}</p>
        <div v-if="bookedRound && bookedSlot(bookedRound)" class="flex flex-wrap gap-2" data-testid="lobby-booking">
          <AppButton class="max-md:min-h-11" size="sm" variant="outline" data-testid="add-to-calendar" @click="addToCalendar">{{ $t('interviewBooking.card.addToCalendar') }}</AppButton>
          <AppButton class="max-md:min-h-11" size="sm" variant="outline" :disabled="joining" data-testid="change-time" @click="changingTime = true">{{ $t('interviewBooking.card.changeTime') }}</AppButton>
          <p v-if="calendarSaved" class="w-full text-xs text-muted-foreground" role="status">{{ $t('interviewBooking.card.saved') }}</p>
        </div>
        <p role="status" class="font-medium">{{ ticket ? $t('tutoring.interviewRoom.ready') : $t('tutoring.interviewRoom.waiting') }}</p>
        <p class="mt-2 text-sm leading-relaxed text-muted-foreground">{{ $t('tutoring.interviewRoom.explain') }}</p>
        <section v-if="roundLink" class="lobby-part mt-3 rounded-xl border border-border p-4" data-testid="lobby-agenda">
          <InterviewAgenda :agenda="agenda" :loading="agendaLoading" :error="agendaFailed" @retry="loadAgenda" />
        </section>
        <section class="lobby-part mt-3 rounded-xl border border-border bg-muted/40 p-4" data-testid="transcript-consent">
          <h2 class="text-sm font-semibold text-foreground">{{ $t('interviewBooking.transcript.heading') }}</h2>
          <label class="mt-2 flex min-h-11 items-start gap-2 text-sm text-foreground">
            <input v-model="allowTranscript" :disabled="joining" type="checkbox" class="mt-0.5" data-testid="choice-transcript">
            <span>
              {{ $t('interviewBooking.transcript.choice') }}
              <span class="block text-xs text-muted-foreground">{{ $t('interviewBooking.transcript.choiceHint') }}</span>
            </span>
          </label>
        </section>
        <section
          v-if="checkAsked"
          class="lobby-part mt-3 rounded-xl border border-border bg-muted/40 p-4"
          data-testid="integrity-consent"
        >
          <h2 class="text-sm font-semibold text-foreground">{{ $t('tutoring.interviewRoom.check.title') }}</h2>
          <details class="mt-2 text-sm" :open="checkChoice === 'run'">
            <summary class="min-h-11 cursor-pointer content-center text-primary">{{ $t('tutoring.lobby.checkDetails') }}</summary>
            <p class="mt-1.5 text-sm leading-relaxed text-muted-foreground">{{ $t('tutoring.interviewRoom.check.what') }}</p>
            <p class="mt-1.5 text-sm leading-relaxed text-muted-foreground">{{ $t('tutoring.interviewRoom.check.shared') }}</p>
            <p class="mt-1.5 text-sm leading-relaxed text-muted-foreground">{{ $t('tutoring.interviewRoom.check.optional') }}</p>
            <label :class="{ 'opacity-60': checkChoice === 'skip' }" class="ms-6 flex min-h-11 items-start gap-2 text-sm text-foreground">
              <input v-model="checkCamera" :disabled="joining || checkChoice === 'skip'" type="checkbox" class="mt-0.5" data-testid="check-camera">
              <span>
                {{ $t('tutoring.interviewRoom.check.camera') }}
                <span class="block text-xs text-muted-foreground">{{ $t('tutoring.interviewRoom.check.cameraHint') }}</span>
              </span>
            </label>
            <label :class="{ 'opacity-60': checkChoice === 'skip' }" class="ms-6 flex min-h-11 items-start gap-2 text-sm text-foreground">
              <input v-model="checkMicrophone" :disabled="joining || checkChoice === 'skip'" type="checkbox" class="mt-0.5" data-testid="check-microphone">
              <span>
                {{ $t('tutoring.interviewRoom.check.voice') }}
                <span class="block text-xs text-muted-foreground">{{ $t('tutoring.interviewRoom.check.voiceHint') }}</span>
              </span>
            </label>
          </details>
          <fieldset :disabled="joining" class="mt-3 grid grid-cols-2 gap-2" :aria-label="$t('tutoring.interviewRoom.check.title')">
            <label class="flex min-h-11 items-center gap-2 rounded-lg border border-border px-2 text-sm text-foreground">
              <input v-model="checkChoice" type="radio" value="run" data-testid="check-run">
              {{ $t('tutoring.interviewRoom.check.run') }}
            </label>
            <label class="flex min-h-11 items-center gap-2 rounded-lg border border-border px-2 text-sm text-foreground">
              <input v-model="checkChoice" type="radio" value="skip" data-testid="check-skip">
              {{ $t('tutoring.interviewRoom.check.skip') }}
            </label>
          </fieldset>
        </section>

        <label class="mt-3 flex min-h-11 items-center gap-3 text-sm">
          <input v-model="autoJoin" type="checkbox" role="switch" data-testid="auto-join">
          {{ $t('tutoring.lobby.autoJoin') }}
        </label>
        <AppAlert v-if="error" variant="error">{{ error }}</AppAlert>
      </template>
      <template #action>
        <p v-if="needsChoice" class="mb-1 text-sm text-muted-foreground">{{ $t('tutoring.interviewRoom.check.choose') }}</p>
        <AppButton class="min-h-11 w-full" :disabled="!ticket || needsChoice" :loading="joining" data-testid="join-interview" @click="join()">
          {{ $t('tutoring.interviewRoom.join') }}
        </AppButton>
      </template>
      <template #privacy>
        <ul class="mt-4 space-y-1.5 text-sm text-muted-foreground">
          <li>• {{ $t('tutoring.interviewRoom.noRecording') }}</li>
          <li>• {{ $t('tutoring.interviewRoom.captions') }}</li>
          <li>• {{ $t('tutoring.interviewRoom.leave') }}</li>
        </ul>

      </template>
    </InterviewLobby>

    <InterviewSlotsSheet v-if="bookedRound && roundLink" :open="changingTime" :application-id="roundLink.application_id" :round="bookedRound"
      @close="changingTime = false" @changed="loadSchedule" />

    <div v-if="unsentHere" class="card p-6" data-testid="integrity-unsent">
      <h2 class="text-sm font-semibold text-foreground">{{ $t('tutoring.interviewRoom.check.unsentTitle') }}</h2>
      <p class="mt-1.5 text-sm text-muted-foreground">{{ $t('tutoring.interviewRoom.check.unsentBody') }}</p>
      <AppAlert v-if="interviewCheck.sendError.value" variant="error" class="mt-3">{{ interviewCheck.sendError.value }}</AppAlert>
      <AppButton class="mt-4 min-h-11" variant="secondary" :loading="retrying" data-testid="integrity-retry" @click="retrySend">
        {{ $t('tutoring.interviewRoom.check.retry') }}
      </AppButton>
    </div>

    <div v-for="s in shared" :key="s.integrity_session_id" class="card p-6" data-testid="integrity-shared">
      <h2 class="text-sm font-semibold text-foreground">{{ $t('tutoring.interviewRoom.check.sharedTitle', { org: s.organization }) }}</h2>
      <dl class="mt-3 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5 text-sm">
        <dt class="text-muted-foreground">{{ $t('tutoring.interviewRoom.check.outcome') }}</dt>
        <dd class="text-foreground">
          {{ s.report.outcome === 'clear' ? $t('tutoring.interviewRoom.check.clear') : $t('tutoring.interviewRoom.check.flagged') }}<template v-if="s.report.score !== null"> · {{ s.report.score }} / 100</template>
        </dd>
        <dt class="text-muted-foreground">{{ $t('tutoring.interviewRoom.check.ran') }}</dt>
        <dd class="text-foreground">{{ $t('tutoring.interviewRoom.check.ranFor', { minutes: minutes(s.report), snapshots: s.report.snapshots }) }}</dd>
        <dt class="text-muted-foreground">{{ $t('tutoring.interviewRoom.check.cameraLabel') }}</dt>
        <dd class="text-foreground">{{ s.report.camera ? $t('tutoring.interviewRoom.check.cameraOn', { percent: s.report.camera_coverage }) : $t('tutoring.interviewRoom.check.cameraOff') }}</dd>
        <dt class="text-muted-foreground">{{ $t('credentials.detail.integrityRung') }}</dt>
        <dd class="text-foreground" data-testid="integrity-shared-rung">{{ $t(`sentinel.trust.rung.${s.report.verification_rung}`) }}</dd>
        <dt class="text-muted-foreground">{{ $t('tutoring.interviewRoom.check.flags') }}</dt>
        <dd class="text-foreground">
          <template v-if="s.report.flags.length">
            <span v-for="f in s.report.flags" :key="f.flag" class="block">{{ $te(flagKey(f.flag)) ? $t(flagKey(f.flag)) : $t('interviews.common.unknown') }} × {{ f.count }}</span>
          </template>
          <template v-else>{{ $t('tutoring.interviewRoom.check.none') }}</template>
        </dd>
      </dl>
      <p class="mt-3 text-xs text-muted-foreground">{{ $t('tutoring.interviewRoom.check.sharedNote') }}</p>
    </div>
  </div>
</template>

<style scoped>
/* Phone: the lobby's details are one plain section, so its parts flatten. */
@media (max-width: 767px) {
  .lobby-part { border-width: 1px 0 0; border-radius: 0; background: transparent; padding-inline: 0; padding-bottom: 0; }
}
</style>

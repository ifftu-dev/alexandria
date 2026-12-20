<script setup lang="ts">
// The offered times of one interview round, in the device's own time zone,
// each marked "Free" or "Clashes with your calendar" from busy times read on
// this device. Where the device has a calendar store the app asks first,
// before any read; "Not now" leaves booking usable without marks. Where it
// has none, the learner can import a calendar file instead.
import { computed, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import type { CalendarAccess, ScheduleRound } from '@/types'
import { AppAlert, AppButton, AppModal, AppTextarea } from '@/components/ui'
import { useInterviewBooking } from '@/composables/useInterviewBooking'
import { errorMessage } from '@/utils/errorMessage'
import { bookedSlot, slotMarks, slotRange, slotShort, slotWindow, slotsByDay, zoneName } from '@/utils/interviewBooking'

const props = defineProps<{ open: boolean; applicationId: string; round: ScheduleRound }>()
const emit = defineEmits<{ close: []; changed: [] }>()

const { t, locale } = useI18n()
const booking = useInterviewBooking()
type Step = 'ask' | 'slots' | 'alternatives' | 'cancel'
const step = ref<Step>('slots')
const access = ref<CalendarAccess | null>(null)
const chosen = ref<string | null>(null)
const note = ref('')
const busyError = ref<string | null>(null)
const error = ref<string | null>(null)
const notice = ref<string | null>(null)
const saving = ref(false)
const importing = ref(false)

const booked = computed(() => bookedSlot(props.round))
const offered = computed(() => props.round.slots.filter(slot => new Date(slot.starts_at).getTime() > Date.now() || slot.state === 'booked'))
const span = computed(() => slotWindow(offered.value))
const busy = computed(() => booking.busyFor(span.value))
const marks = computed(() => slotMarks(offered.value, busy.value))
const days = computed(() => slotsByDay(offered.value, locale.value))
const zone = computed(() => zoneName(new Date(offered.value[0]?.starts_at ?? Date.now()), locale.value))
const choice = computed(() => offered.value.find(slot => slot.slot_id === chosen.value) ?? null)
const fileOnly = computed(() => access.value?.platform_support === 'file_only')
const denied = computed(() => access.value?.platform_support === 'native' && access.value.permission === 'denied')

async function readBusy() {
  if (!span.value || access.value?.platform_support !== 'native' || access.value.permission !== 'granted') return
  busyError.value = null
  try { await booking.readDevice(span.value) }
  catch (cause) { busyError.value = errorMessage(cause) }
}

watch(() => props.open, async open => {
  if (!open) return
  step.value = 'slots'
  chosen.value = booked.value?.slot_id ?? null
  error.value = null
  notice.value = null
  note.value = ''
  try {
    access.value = await booking.loadAccess()
  } catch {
    access.value = { platform_support: 'file_only', permission: 'not_asked' }
  }
  if (booking.shouldAsk(access.value)) step.value = 'ask'
  else await readBusy()
}, { immediate: true })

function notNow() {
  booking.decline()
  step.value = 'slots'
}

async function allow() {
  try { access.value = await booking.requestAccess() }
  catch (cause) { busyError.value = errorMessage(cause) }
  step.value = 'slots'
  await readBusy()
}

async function importFile() {
  if (!span.value) return
  importing.value = true
  busyError.value = null
  try { await booking.importFile(span.value) }
  catch { busyError.value = t('interviewBooking.slots.importError') }
  finally { importing.value = false }
}

async function apply(change: Parameters<typeof booking.change>[3]) {
  saving.value = true
  error.value = null
  try {
    const result = await booking.change(props.applicationId, props.round.round_id, props.round.revision, change)
    if (result.outcome === 'done') {
      emit('changed')
      emit('close')
      return
    }
    // The round moved on; the page reads it again and the learner chooses afresh.
    notice.value = t(result.outcome === 'slot_unavailable' ? 'interviewBooking.slots.taken' : 'interviewBooking.slots.changed')
    step.value = 'slots'
    emit('changed')
  } catch (cause) {
    error.value = errorMessage(cause)
  } finally {
    saving.value = false
  }
}

const book = () => chosen.value && apply({ action: 'book', slot_id: chosen.value })
const askOthers = () => apply({ action: 'alternatives', note: note.value.trim() })
const cancelInterview = () => apply({ action: 'cancel' })
</script>

<template>
  <AppModal v-if="step === 'ask'" :open="open" phone-sheet max-width="28rem" :title="$t('interviewBooking.ask.title')" @close="notNow">
    <ul class="space-y-2.5 text-sm text-foreground">
      <li v-for="line in (['busyOnly', 'notDetails', 'staysHere'] as const)" :key="line" class="flex items-start gap-2.5">
        <svg class="mt-0.5 h-4 w-4 shrink-0 text-success-text" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="M5 13l4 4L19 7" /></svg>
        {{ $t(`interviewBooking.ask.${line}`) }}
      </li>
    </ul>
    <template #footer>
      <div class="sheet-actions flex justify-end gap-2">
        <AppButton class="max-md:min-h-11" variant="ghost" data-testid="calendar-not-now" @click="notNow">{{ $t('interviewBooking.ask.notNow') }}</AppButton>
        <AppButton class="max-md:min-h-11" data-testid="calendar-allow" @click="allow">{{ $t('interviewBooking.ask.allow') }}</AppButton>
      </div>
    </template>
  </AppModal>

  <AppModal v-else :open="open" phone-sheet max-width="30rem" @close="emit('close')">
    <template #header>
      <h2 class="text-base font-semibold">{{ $t(step === 'cancel' ? 'interviewBooking.slots.cancelTitle' : 'interviewBooking.slots.title') }}</h2>
      <p class="text-xs text-muted-foreground">{{ $t('interviewBooking.slots.subtitle', { round: round.title || $t('interviewBooking.card.untitled'), minutes: round.duration_minutes, zone }) }}</p>
    </template>

    <div v-if="step === 'alternatives'" class="space-y-3">
      <AppTextarea v-model="note" :label="$t('interviewBooking.slots.noteLabel')" :placeholder="$t('interviewBooking.slots.notePlaceholder')" :maxlength="1000" :rows="3" />
      <AppAlert v-if="error" variant="error">{{ error }}</AppAlert>
    </div>

    <div v-else-if="step === 'cancel'" class="space-y-3">
      <p class="text-sm text-foreground">{{ $t('interviewBooking.slots.cancelBody') }}</p>
      <AppAlert v-if="error" variant="error">{{ error }}</AppAlert>
    </div>

    <div v-else class="space-y-3" data-testid="interview-slots">
      <AppAlert v-if="notice" variant="warning">{{ notice }}</AppAlert>
      <p v-if="busy" class="flex items-center gap-2 text-xs text-muted-foreground" data-testid="calendar-checked">
        <svg class="h-4 w-4 shrink-0" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="M8 7V3m8 4V3m-9 8h10M5 21h14a2 2 0 002-2V7a2 2 0 00-2-2H5a2 2 0 00-2 2v12a2 2 0 002 2z" /></svg>
        {{ $t(booking.busySource.value === 'file' ? 'interviewBooking.slots.checkedFile' : 'interviewBooking.slots.checked') }}
      </p>
      <p v-if="busy && booking.skipped.value" class="text-xs text-muted-foreground">{{ $t('interviewBooking.slots.skipped') }}</p>
      <AppAlert v-if="denied && !busy" variant="warning">{{ $t('interviewBooking.slots.denied') }}</AppAlert>
      <div v-if="(fileOnly || denied) && !busy" class="file-box flex flex-wrap items-center gap-2 rounded-lg border border-dashed border-border p-3" data-testid="calendar-file">
        <p class="min-w-0 flex-1 text-xs text-muted-foreground">{{ $t(denied ? 'interviewBooking.slots.deniedFile' : 'interviewBooking.slots.fileOnly') }}</p>
        <AppButton class="max-md:min-h-11" size="sm" variant="outline" :loading="importing" data-testid="calendar-import" @click="importFile">{{ $t('interviewBooking.slots.import') }}</AppButton>
      </div>
      <p v-if="busyError" class="text-xs text-muted-foreground" role="status">{{ busyError }}</p>

      <p v-if="!offered.length" class="text-sm text-muted-foreground">{{ $t('interviewBooking.slots.noSlots') }}</p>
      <fieldset v-for="day in days" :key="day.day" class="min-w-0 space-y-1.5 max-md:space-y-0">
        <legend class="mb-1.5 text-xs font-semibold uppercase tracking-wider text-muted-foreground">{{ day.day }}</legend>
        <label v-for="slot in day.slots" :key="slot.slot_id"
          class="slot flex min-h-11 cursor-pointer items-center gap-3 rounded-lg border px-3 py-2"
          :class="chosen === slot.slot_id ? 'border-primary bg-primary/5' : 'border-border'">
          <input v-model="chosen" type="radio" name="interview-slot" :value="slot.slot_id" class="h-4 w-4 accent-[var(--app-primary)]">
          <span class="min-w-0 flex-1 text-sm font-medium tabular-nums text-foreground">
            {{ slotRange(slot, locale) }}
            <span v-if="slot.state === 'booked'" class="block text-xs font-normal text-muted-foreground">{{ $t('interviewBooking.slots.current') }}</span>
          </span>
          <span v-if="marks[slot.slot_id] === 'free'" class="badge badge-success">{{ $t('interviewBooking.slots.free') }}</span>
          <span v-else-if="marks[slot.slot_id] === 'clash'" class="badge badge-warning">{{ $t('interviewBooking.slots.clash') }}</span>
        </label>
      </fieldset>
      <div class="flex flex-wrap gap-x-4">
        <button type="button" class="min-h-11 text-sm font-medium text-primary-text hover:underline" data-testid="slots-none" @click="step = 'alternatives'">{{ $t('interviewBooking.slots.none') }}</button>
        <button v-if="booked" type="button" class="min-h-11 text-sm font-medium text-muted-foreground hover:underline" data-testid="slots-cancel" @click="step = 'cancel'">{{ $t('interviewBooking.slots.cancelInterview') }}</button>
      </div>
      <AppAlert v-if="error" variant="error">{{ error }}</AppAlert>
    </div>

    <template #footer>
      <div class="sheet-actions flex justify-end gap-2">
        <AppButton class="max-md:min-h-11" variant="ghost" @click="step === 'slots' ? emit('close') : step = 'slots'">
          {{ step === 'slots' ? $t('common.actions.cancel') : $t('common.actions.back') }}
        </AppButton>
        <AppButton v-if="step === 'alternatives'" class="max-md:min-h-11" :loading="saving" :disabled="!note.trim()" data-testid="slots-send-note" @click="askOthers">{{ $t('interviewBooking.slots.sendNote') }}</AppButton>
        <AppButton v-else-if="step === 'cancel'" class="max-md:min-h-11" variant="danger" :loading="saving" data-testid="slots-confirm-cancel" @click="cancelInterview">{{ $t('interviewBooking.slots.cancelConfirm') }}</AppButton>
        <AppButton v-else class="max-md:min-h-11" :loading="saving" :disabled="!choice || choice.slot_id === booked?.slot_id" data-testid="slots-book" @click="book">
          {{ choice && choice.slot_id !== booked?.slot_id ? $t(booked ? 'interviewBooking.slots.moveTo' : 'interviewBooking.slots.book', { time: slotShort(choice, locale) }) : $t('interviewBooking.slots.bookNone') }}
        </AppButton>
      </div>
    </template>
  </AppModal>
</template>

<style scoped>
@media (max-width: 700px) {
  .sheet-actions { flex-direction: column-reverse; }
  .sheet-actions > * { width: 100%; min-height: 44px; }
  /* Phone: one container, the sheet; rows and the file note are plain. */
  .slot, .file-box { border-color: transparent; background: transparent; padding-inline: 0; }
}
</style>

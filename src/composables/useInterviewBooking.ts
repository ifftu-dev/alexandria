// An application's interview rounds (agenda and booking, read from its
// Cloud) and the calendar marks on offered times, worked out on this device.
//
// Busy times live only in this module's memory for as long as the app runs:
// they are never stored or sent. A "Not now" to the calendar ask holds for
// this run, so the next slot list asks again after a restart.
import { readonly, ref } from 'vue'
import { useLocalApi } from '@/composables/useLocalApi'
import type {
  BusyImport, BusyWindow, CalendarAccess, InterviewAgenda, InterviewRoundLink, InterviewSchedule,
  ScheduleChange, ScheduleChangeResult,
} from '@/types'
import { downloadTextFile } from '@/utils/downloadFile'

export type BusySource = 'device' | 'file'

const access = ref<CalendarAccess | null>(null)
const busy = ref<BusyWindow[] | null>(null)
const busySource = ref<BusySource | null>(null)
const skipped = ref(0)
/** The span the busy times were read for; marks outside it are unknown. */
const covered = ref<{ from: string; to: string } | null>(null)
let declined = false

export function useInterviewBooking() {
  const { invoke } = useLocalApi()

  const schedule = (applicationId: string) => invoke<InterviewSchedule>('interview_schedule', { applicationId })
  const agenda = (applicationId: string, roundId: string) => invoke<InterviewAgenda>('interview_agenda', { applicationId, roundId })
  const roundFor = (cloud: string, interviewId: string) => invoke<InterviewRoundLink | null>('interview_round_for', { cloud, interviewId })
  const change = (applicationId: string, roundId: string, expectedRevision: number, next: ScheduleChange) =>
    invoke<ScheduleChangeResult>('interview_schedule_change', { applicationId, roundId, expectedRevision, change: next })

  /** Save the booked time of a round as a calendar file. */
  async function saveToCalendar(applicationId: string, roundId: string, summary: string, description: string) {
    const text = await invoke<string>('interview_slot_ics', { applicationId, roundId, summary, description })
    downloadTextFile('interview.ics', text, 'text/calendar')
  }

  async function loadAccess(): Promise<CalendarAccess> {
    access.value = await invoke<CalendarAccess>('device_calendar_access')
    return access.value
  }

  /** Whether opening a slot list should ask for calendar access first. */
  function shouldAsk(current: CalendarAccess) {
    return current.platform_support === 'native' && current.permission === 'not_asked' && !declined
  }

  function decline() {
    declined = true
  }

  async function requestAccess(): Promise<CalendarAccess> {
    access.value = await invoke<CalendarAccess>('device_calendar_request')
    return access.value
  }

  function keep(result: BusyImport, source: BusySource, window: { from: string; to: string }) {
    covered.value = window
    busy.value = result.windows
    skipped.value = result.skipped
    busySource.value = source
  }

  /** Busy times from the device's calendars within the window. */
  async function readDevice(window: { from: string; to: string }) {
    keep(await invoke<BusyImport>('device_calendar_busy', window), 'device', window)
  }

  /**
   * Busy times from a calendar file the learner picks. False when they
   * picked nothing. The file's text is handed over and dropped.
   */
  async function importFile(window: { from: string; to: string }): Promise<boolean> {
    const { open } = await import('@tauri-apps/plugin-dialog')
    const picked = await open({ multiple: false, directory: false, filters: [{ name: 'iCalendar', extensions: ['ics', 'ical', 'ifb', 'icalendar'] }] })
    if (typeof picked !== 'string') return false
    const { readTextFile } = await import('@tauri-apps/plugin-fs')
    const contents = await readTextFile(picked)
    keep(await invoke<BusyImport>('device_calendar_import_file', { contents, ...window }), 'file', window)
    return true
  }

  /** Busy times read for a span that covers `window`, else null. */
  function busyFor(window: { from: string; to: string } | null): readonly BusyWindow[] | null {
    const span = covered.value
    if (!window || !span || !busy.value) return null
    return span.from <= window.from && span.to >= window.to ? busy.value : null
  }

  return {
    schedule, agenda, roundFor, change, saveToCalendar,
    access: readonly(access), busy: readonly(busy), busySource: readonly(busySource), skipped: readonly(skipped),
    busyFor, loadAccess, shouldAsk, decline, requestAccess, readDevice, importFile,
  }
}

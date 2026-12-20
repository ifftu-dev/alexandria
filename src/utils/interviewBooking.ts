// Offered interview times, shown in the device's own time zone and checked
// against busy times read on this device. Pure helpers: nothing here reads a
// calendar or talks to Cloud.
import type { BusyWindow, ScheduleRound, ScheduleSlot } from '@/types'
import type { RouteLocationRaw } from 'vue-router'

export type SlotMark = 'free' | 'clash'

const ms = (iso: string) => new Date(iso).getTime()

/** Free or Clashes for each slot, by slot id; empty without busy times. */
export function slotMarks(slots: readonly ScheduleSlot[], busy: readonly BusyWindow[] | null): Record<string, SlotMark> {
  if (!busy) return {}
  const windows = busy.map(window => [ms(window.starts_at), ms(window.ends_at)] as const)
  return Object.fromEntries(slots.map(slot => {
    const [start, end] = [ms(slot.starts_at), ms(slot.ends_at)]
    return [slot.slot_id, windows.some(([from, to]) => from < end && to > start) ? 'clash' : 'free']
  }))
}

/** The window of time the slots cover, to read busy times for. */
export function slotWindow(slots: readonly ScheduleSlot[]): { from: string; to: string } | null {
  if (!slots.length) return null
  const from = Math.min(...slots.map(slot => ms(slot.starts_at)))
  const to = Math.max(...slots.map(slot => ms(slot.ends_at)))
  return { from: new Date(from).toISOString(), to: new Date(to).toISOString() }
}

/** Slots grouped by their local day, in time order, with the day's heading. */
export function slotsByDay(slots: readonly ScheduleSlot[], locale: string, timeZone?: string): { day: string; slots: ScheduleSlot[] }[] {
  const format = new Intl.DateTimeFormat(locale, { weekday: 'short', day: 'numeric', month: 'short', timeZone })
  const days = new Map<string, ScheduleSlot[]>()
  for (const slot of [...slots].sort((a, b) => ms(a.starts_at) - ms(b.starts_at))) {
    const day = format.format(new Date(slot.starts_at))
    days.set(day, [...(days.get(day) ?? []), slot])
  }
  return [...days].map(([day, list]) => ({ day, slots: list }))
}

/** "10:30–11:30" in local time. */
export function slotRange(slot: Pick<ScheduleSlot, 'starts_at' | 'ends_at'>, locale: string, timeZone?: string): string {
  const format = new Intl.DateTimeFormat(locale, { hour: '2-digit', minute: '2-digit', timeZone })
  return `${format.format(new Date(slot.starts_at))}–${format.format(new Date(slot.ends_at))}`
}

/** "Fri 10:30": a slot named on a button. */
export function slotShort(slot: Pick<ScheduleSlot, 'starts_at'>, locale: string, timeZone?: string): string {
  return new Intl.DateTimeFormat(locale, { weekday: 'short', hour: '2-digit', minute: '2-digit', timeZone }).format(new Date(slot.starts_at))
}

/** "Fri 19 Dec · 10:30–11:30 IST". */
export function slotLong(slot: Pick<ScheduleSlot, 'starts_at' | 'ends_at'>, locale: string, timeZone?: string): string {
  const day = new Intl.DateTimeFormat(locale, { weekday: 'short', day: 'numeric', month: 'short', timeZone }).format(new Date(slot.starts_at))
  return `${day} · ${slotRange(slot, locale, timeZone)} ${zoneName(new Date(slot.starts_at), locale, timeZone)}`.trim()
}

/** The device's short zone name at `at` ("IST", "GMT+1"). */
export function zoneName(at: Date, locale: string, timeZone?: string): string {
  return new Intl.DateTimeFormat(locale, { timeZoneName: 'short', timeZone }).formatToParts(at)
    .find(part => part.type === 'timeZoneName')?.value ?? ''
}

/** The round's booked slot, if any. */
export function bookedSlot(round: ScheduleRound): ScheduleSlot | null {
  return round.slots.find(slot => slot.state === 'booked') ?? null
}

/**
 * The agenda item a live call is on, `elapsed` minutes in, and how far into
 * it; null before the start or after the last item.
 */
export function currentItem(minutes: readonly number[], elapsed: number): { index: number; into: number } | null {
  if (elapsed < 0) return null
  let start = 0
  for (const [index, length] of minutes.entries()) {
    if (elapsed < start + length) return { index, into: Math.floor(elapsed - start) }
    start += length
  }
  return null
}

/**
 * The candidate's waiting room for an interview. The application page joins
 * through this: `link` names the application round that holds the call, so
 * the room shows its agenda without looking it up.
 */
export function interviewRoomRoute(cloud: string, interviewId: string, link?: { applicationId: string; roundId: string }): RouteLocationRaw {
  return {
    path: `/interview-room/${encodeURIComponent(interviewId)}`,
    query: { cloud, ...(link ? { application: link.applicationId, round: link.roundId } : {}) },
  }
}

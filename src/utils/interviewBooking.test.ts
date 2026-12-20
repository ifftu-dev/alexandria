import { describe, expect, it } from 'vitest'
import type { ScheduleSlot } from '@/types'
import { currentItem, interviewRoomRoute, slotMarks, slotRange, slotsByDay, slotWindow } from './interviewBooking'

const slot = (id: string, start: string, end: string): ScheduleSlot => ({
  round_id: 'r', slot_id: id, starts_at: start, ends_at: end, zone: 'Asia/Kolkata', state: 'offered',
})
const slots = [
  slot('b', '2026-12-19T08:30:00Z', '2026-12-19T09:30:00Z'),
  slot('a', '2026-12-19T05:00:00Z', '2026-12-19T06:00:00Z'),
  slot('c', '2026-12-22T05:30:00Z', '2026-12-22T06:30:00Z'),
]

describe('interview booking helpers', () => {
  it('marks a slot that overlaps a busy time as a clash and touching ones as free', () => {
    const marks = slotMarks(slots, [
      { starts_at: '2026-12-19T09:00:00Z', ends_at: '2026-12-19T09:15:00Z' },
      { starts_at: '2026-12-19T04:00:00Z', ends_at: '2026-12-19T05:00:00Z' },
    ])
    expect(marks).toEqual({ a: 'free', b: 'clash', c: 'free' })
    expect(slotMarks(slots, null)).toEqual({})
  })

  it('reads busy times for the span the slots cover', () => {
    expect(slotWindow(slots)).toEqual({ from: '2026-12-19T05:00:00.000Z', to: '2026-12-22T06:30:00.000Z' })
    expect(slotWindow([])).toBeNull()
  })

  it('groups slots by local day in time order', () => {
    const days = slotsByDay(slots, 'en-GB', 'Asia/Kolkata')
    expect(days.map(day => day.slots.map(s => s.slot_id))).toEqual([['a', 'b'], ['c']])
    expect(days[0]?.day).toBe('Sat 19 Dec')
    expect(slotRange(slots[1]!, 'en-GB', 'Asia/Kolkata')).toBe('10:30–11:30')
  })

  it('finds the agenda item a call is on', () => {
    expect(currentItem([5, 20, 15], 17)).toEqual({ index: 1, into: 12 })
    expect(currentItem([5, 20, 15], 0)).toEqual({ index: 0, into: 0 })
    expect(currentItem([5, 20, 15], 40)).toBeNull()
    expect(currentItem([5], -1)).toBeNull()
  })

  it('joins the room with the round it belongs to', () => {
    expect(interviewRoomRoute('https://c.example', 'i 1', { applicationId: 'a1', roundId: 'r1' })).toEqual({
      path: '/interview-room/i%201', query: { cloud: 'https://c.example', application: 'a1', round: 'r1' },
    })
  })
})

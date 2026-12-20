import { computed } from 'vue'
import { describe, expect, it, vi } from 'vitest'

const invoke = vi.hoisted(() => vi.fn())
vi.mock('@/composables/useLocalApi', () => ({ useLocalApi: () => ({ invoke }) }))

import { useInterviewBooking } from '../useInterviewBooking'

describe('useInterviewBooking', () => {
  it('marks follow a calendar read made after the slot list opened', async () => {
    const booking = useInterviewBooking()
    const span = { from: '2027-01-04T09:00:00Z', to: '2027-01-05T18:00:00Z' }
    // The sheet asks before anything was read, then reads.
    const busy = computed(() => booking.busyFor(span))
    expect(busy.value).toBeNull()

    const windows = [{ starts_at: '2027-01-04T10:00:00Z', ends_at: '2027-01-04T11:00:00Z' }]
    invoke.mockResolvedValueOnce({ windows, skipped: 0 })
    await booking.readDevice(span)
    expect(invoke).toHaveBeenCalledWith('device_calendar_busy', span)
    expect(busy.value).toEqual(windows)

    // A wider list than the read covered has no marks.
    expect(booking.busyFor({ from: span.from, to: '2027-01-09T00:00:00Z' })).toBeNull()
  })
})

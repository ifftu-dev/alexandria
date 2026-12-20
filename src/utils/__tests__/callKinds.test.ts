import { describe, expect, it } from 'vitest'
import { callSurface, callHome, callScreen, callWording, sharesInvites } from '../callKinds'

describe('call kinds', () => {
  it('offers invites only for open tutoring', () => {
    expect(sharesInvites('tutoring')).toBe(true)
    expect(sharesInvites(undefined)).toBe(true)
    for (const kind of ['classroom', 'interview_panel', 'interview_candidate', 'interview_assistant', 'plugin'] as const) {
      expect(sharesInvites(kind)).toBe(false)
    }
  })

  it('opens each kind on its own screen', () => {
    expect(callScreen({ id: 's1', kind: 'tutoring' })).toBe('/tutoring/s1')
    expect(callScreen({ id: 's1', kind: 'classroom', context_id: 'c1' })).toBe('/classrooms/c1')
    expect(callScreen({ id: 's1', kind: 'interview_panel', context_id: 'i1' })).toBe('/panel/i1')
    expect(callScreen({ id: 's1', kind: 'interview_assistant', context_id: 'i1' })).toBe('/interviews/i1')
    expect(callScreen({ id: 's1', kind: 'interview_candidate', context_id: 'i1' })).toBe('/interview-call/s1')
  })

  it('never sends an interview or classroom back to Live Tutoring', () => {
    expect(callHome({ id: 's1', kind: 'tutoring' })).toBe('/tutoring')
    expect(callHome({ id: 's1', kind: 'classroom', context_id: 'c1' })).toBe('/classrooms/c1')
    expect(callHome({ id: 's1', kind: 'interview_panel', context_id: 'i1' })).toBe('/panel/i1')
    expect(callHome({ id: 's1', kind: 'interview_candidate', context_id: 'i1' }, 'https://cloud.example'))
      .toBe('/interview-room/i1?cloud=https%3A%2F%2Fcloud.example')
    // Without its Cloud address the waiting room cannot load; fall back to
    // the organisations list, where the interview is listed.
    expect(callHome({ id: 's1', kind: 'interview_candidate', context_id: 'i1' })).toBe('/settings/organisations')
  })
})

describe('call surfaces', () => {
  const hostPanels = ['guide', 'transcript', 'notes', 'chat', 'people']
  const hostBar = ['microphone', 'camera', 'share', 'captions', 'chat', 'guide', 'end']
  const guestBar = ['microphone', 'camera', 'share', 'captions', 'chat', 'leave']
  const hostPhone = ['microphone', 'camera', 'guide', 'chat', 'end']
  const guestPhone = ['microphone', 'camera', 'captions', 'chat', 'leave']
  const candidateBar = ['microphone', 'camera', 'share', 'captions', 'agenda', 'chat', 'leave']
  const candidatePhone = ['microphone', 'camera', 'agenda', 'chat', 'leave']
  it.each([
    ['interview_assistant', true, hostPanels, hostBar, hostPhone],
    ['interview_panel', false, hostPanels, hostBar, hostPhone],
    ['interview_panel', true, [...hostPanels, 'signals'], hostBar, hostPhone],
    ['interview_candidate', true, ['agenda', 'transcript', 'chat', 'people'], candidateBar, candidatePhone],
    ['tutoring', false, ['chat', 'people', 'invite'], guestBar, guestPhone],
  ] as const)('%s with voice checks %s', (kind, voiceChecks, panels, desktop, phone) => {
    expect(callSurface(kind, voiceChecks)).toEqual({ panels, desktop, phone })
  })
})

describe('mini call window wording', () => {
  it.each([
    ['tutoring', 'tutoring.header.title', 'tutoring.pip.previewAlt'],
    [null, 'tutoring.header.title', 'tutoring.pip.previewAlt'],
    ['interview_candidate', 'interviews.call.title', 'interviews.call.preview'],
    ['interview_panel', 'interviews.call.title', 'interviews.call.preview'],
    ['interview_assistant', 'interviews.call.title', 'interviews.call.preview'],
  ] as const)('%s calls itself by its own kind', (kind, title, preview) => {
    expect(callWording(kind)).toEqual({ title, preview })
  })
})

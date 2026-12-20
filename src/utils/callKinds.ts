// What each kind of call is for, and where its screens are.
//
// Every call rides the same engine, but a tutoring session, a classroom call
// and an interview are different things to the people in them. The kind is
// recorded with the call (tutoring_sessions.kind) and these helpers turn it
// into routes, so the mini window and the call screen send people back to
// the right place instead of always to Live Tutoring.

import type { CallKind } from '@/types'
import type { MessageKey } from '@/i18n/keys'

export type { CallKind }

export interface CallRecord {
  id: string
  kind?: CallKind | null
  context_id?: string | null
}

/** Only open tutoring offers an invite link or QR code to share. */
export function sharesInvites(kind: CallKind | null | undefined): boolean {
  return (kind ?? 'tutoring') === 'tutoring'
}

/** The screen that shows this call while it is live. */
export function callScreen(call: CallRecord): string {
  const ctx = call.context_id
  switch (call.kind ?? 'tutoring') {
    case 'classroom':
      return ctx ? `/classrooms/${ctx}` : '/classrooms'
    case 'interview_panel':
      return ctx ? `/panel/${ctx}` : '/settings/organisations'
    case 'interview_assistant':
      return ctx ? `/interviews/${ctx}` : '/interviews'
    case 'interview_candidate':
      return `/interview-call/${call.id}`
    case 'plugin':
      return '/'
    default:
      return `/tutoring/${call.id}`
  }
}

/**
 * Where leaving a call takes you: its kind's home, never Live Tutoring for
 * an interview or a classroom. `cloud` is the candidate's Alexandria Cloud
 * address, which their waiting room needs.
 */
export function callHome(call: CallRecord | null | undefined, cloud?: string | null): string {
  const ctx = call?.context_id
  switch (call?.kind ?? 'tutoring') {
    case 'classroom':
      return ctx ? `/classrooms/${ctx}` : '/classrooms'
    case 'interview_panel':
      return ctx ? `/panel/${ctx}` : '/settings/organisations'
    case 'interview_assistant':
      return ctx ? `/interviews/${ctx}` : '/interviews'
    case 'interview_candidate':
      return ctx && cloud ? `/interview-room/${ctx}?cloud=${encodeURIComponent(cloud)}` : '/settings/organisations'
    case 'plugin':
      return '/'
    default:
      return '/tutoring'
  }
}

export type ShellKind = Extract<CallKind, 'interview_assistant' | 'interview_panel' | 'interview_candidate' | 'tutoring'>
export type CallPanel = 'agenda' | 'guide' | 'transcript' | 'notes' | 'chat' | 'people' | 'signals' | 'invite'
export type CallControl = 'microphone' | 'camera' | 'share' | 'captions' | 'agenda' | 'chat' | 'guide' | 'end' | 'leave'

export function callSurface(kind: ShellKind, voiceChecks: boolean): {
  panels: CallPanel[], desktop: CallControl[], phone: CallControl[]
} {
  const host = kind === 'interview_assistant' || kind === 'interview_panel'
  // The candidate gets the round's agenda and their own transcript first.
  const candidate = kind === 'interview_candidate'
  const panels: CallPanel[] = host ? ['guide', 'transcript', 'notes', 'chat', 'people']
    : candidate ? ['agenda', 'transcript', 'chat', 'people'] : ['chat', 'people']
  if (kind === 'interview_panel' && voiceChecks) panels.push('signals')
  if (sharesInvites(kind)) panels.push('invite')
  return {
    panels,
    desktop: host ? ['microphone', 'camera', 'share', 'captions', 'chat', 'guide', 'end']
      : candidate ? ['microphone', 'camera', 'share', 'captions', 'agenda', 'chat', 'leave']
        : ['microphone', 'camera', 'share', 'captions', 'chat', 'leave'],
    phone: host ? ['microphone', 'camera', 'guide', 'chat', 'end']
      : candidate ? ['microphone', 'camera', 'agenda', 'chat', 'leave'] : ['microphone', 'camera', 'captions', 'chat', 'leave'],
  }
}

/**
 * What the mini call window calls a call: its fallback title and the name of
 * its preview. An interview is never called tutoring.
 */
export function callWording(kind: CallKind | null | undefined): { title: MessageKey, preview: MessageKey } {
  return kind?.startsWith('interview_')
    ? { title: 'interviews.call.title', preview: 'interviews.call.preview' }
    : { title: 'tutoring.header.title', preview: 'tutoring.pip.previewAlt' }
}

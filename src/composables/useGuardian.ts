// Guardian-link state for both sides: a parent's children list and a
// ward's "linked adults" view, plus typed accessors over sanitized
// per-recipient activity items, pause/resume, assessment disclosure
// locking, one-time selective sharing, and outbound delivery status.

import { computed, readonly, ref } from 'vue'

import type {
  AssessmentDisclosureInput,
  AssessmentDisclosurePreview,
  AssessmentDisclosureRecord,
  GuardianActivityItemRecord,
  GuardianLinkInfo,
  GuardianNotebook,
  NotebookCover,
  LocalNotebook,
  GuardianOutboxRecord,
  GuardianShareRecord,
  OneTimeShareInput,
  OneTimeSharePreview,
  PauseNoticePreview,
} from '@/types'

import { useLocalApi } from './useLocalApi'
import { onProfileLocked, onProfileReady } from './useProfiles'

const { invoke } = useLocalApi()

const links = ref<GuardianLinkInfo[]>([])
const loaded = ref(false)
let profileGeneration = 0

const children = computed(() => links.value.filter(l => l.side === 'guardian' && l.status !== 'revoked'))
const guardians = computed(() => links.value.filter(l => l.side === 'ward' && l.status !== 'revoked'))

async function refreshLinks(): Promise<GuardianLinkInfo[]> {
  const generation = profileGeneration
  try {
    const refreshed = await invoke<GuardianLinkInfo[]>('guardian_list_links')
    if (generation === profileGeneration) links.value = refreshed
  } catch {
    if (generation === profileGeneration) links.value = []
  }
  if (generation === profileGeneration) loaded.value = true
  return generation === profileGeneration ? links.value : []
}

async function acceptInvite(code: string): Promise<GuardianLinkInfo> {
  const generation = profileGeneration
  const link = await invoke<GuardianLinkInfo>('guardian_accept_invite', { code })
  if (generation === profileGeneration) await refreshLinks()
  return link
}

async function syncNow(): Promise<number> {
  const generation = profileGeneration
  const rows = await invoke<number>('guardian_sync_now')
  if (generation === profileGeneration) await refreshLinks()
  return rows
}

async function revokeLink(linkId: string): Promise<void> {
  const generation = profileGeneration
  await invoke('guardian_revoke_link', { linkId })
  if (generation === profileGeneration) await refreshLinks()
}

async function previewPauseLink(linkId: string): Promise<PauseNoticePreview> {
  return invoke<PauseNoticePreview>('guardian_preview_pause_link', { linkId })
}

async function pauseLink(linkId: string, privateReason?: string | null): Promise<GuardianLinkInfo> {
  const generation = profileGeneration
  const updated = await invoke<GuardianLinkInfo>('guardian_pause_link', {
    linkId,
    privateReason: privateReason ?? null,
  })
  if (generation === profileGeneration) await refreshLinks()
  return updated
}

async function resumeLink(linkId: string): Promise<GuardianLinkInfo> {
  const generation = profileGeneration
  const updated = await invoke<GuardianLinkInfo>('guardian_resume_link', { linkId })
  if (generation === profileGeneration) await refreshLinks()
  return updated
}

async function previewOneTimeShare(input: OneTimeShareInput): Promise<OneTimeSharePreview> {
  return invoke<OneTimeSharePreview>('guardian_preview_one_time_share', { input })
}

async function sendOneTimeShare(input: OneTimeShareInput): Promise<GuardianShareRecord[]> {
  return invoke<GuardianShareRecord[]>('guardian_send_one_time_share', { input })
}

async function listShares(linkId?: string | null): Promise<GuardianShareRecord[]> {
  return invoke<GuardianShareRecord[]>('guardian_list_shares', { linkId: linkId ?? null })
}

async function previewAssessmentDisclosure(
  attemptId: string,
  isPractice: boolean,
): Promise<AssessmentDisclosurePreview[]> {
  return invoke<AssessmentDisclosurePreview[]>('guardian_preview_assessment_disclosure', {
    attemptId,
    isPractice,
  })
}

async function lockAssessmentDisclosure(
  attemptId: string,
  isPractice: boolean,
  entries: AssessmentDisclosureInput[],
): Promise<AssessmentDisclosureRecord[]> {
  return invoke<AssessmentDisclosureRecord[]>('guardian_lock_assessment_disclosure', {
    attemptId,
    isPractice,
    entries,
  })
}

/** Sanitized received activity items for one child link (guardian side). */
async function listActivityItems(linkId: string): Promise<GuardianActivityItemRecord[]> {
  return invoke<GuardianActivityItemRecord[]>('guardian_list_activity_items', { linkId })
}

/** Ward-side outbound queue records (optionally filtered to one link). */
async function listOutbox(linkId?: string | null): Promise<GuardianOutboxRecord[]> {
  return invoke<GuardianOutboxRecord[]>('guardian_list_outbox', { linkId: linkId ?? null })
}

/** Sanitized child activity rows for one logical table (guardian side). */
async function childActivity<T = Record<string, unknown>>(
  linkId: string,
  table: string,
): Promise<T[]> {
  return invoke<T[]>('guardian_get_child_activity', { linkId, table })
}

/** Age computed from the synced birthdate, if known. */
export function childAge(link: GuardianLinkInfo): number | null {
  if (!link.child_birthdate) return null
  const born = new Date(`${link.child_birthdate}T00:00:00Z`)
  if (Number.isNaN(born.getTime())) return null
  const now = new Date()
  let age = now.getUTCFullYear() - born.getUTCFullYear()
  const monthDay = (d: Date) => (d.getUTCMonth() + 1) * 100 + d.getUTCDate()
  if (monthDay(now) < monthDay(born)) age -= 1
  return age
}

onProfileReady(() => {
  void refreshLinks()
})
onProfileLocked(() => {
  profileGeneration += 1
  links.value = []
  loaded.value = false
})

export function useGuardian() {
  return {
    links: readonly(links),
    loaded: readonly(loaded),
    children,
    guardians,
    refreshLinks,
    acceptInvite,
    syncNow,
    revokeLink,
    previewPauseLink,
    pauseLink,
    resumeLink,
    previewOneTimeShare,
    sendOneTimeShare,
    listShares,
    previewAssessmentDisclosure,
    lockAssessmentDisclosure,
    listActivityItems,
    listOutbox,
    childActivity,
    getNotebook: (linkId: string) => invoke<GuardianNotebook>('guardian_get_notebook', { linkId }),
    localNotebooks: () => invoke<LocalNotebook[]>('guardian_list_local_notebooks'),
    getMyCover: () => invoke<NotebookCover>('guardian_get_my_cover'),
    setMyCover: (cover: NotebookCover) => invoke<void>('guardian_set_my_cover', { cover }),
  }
}

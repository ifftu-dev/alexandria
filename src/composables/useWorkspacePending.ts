// What is waiting in each workspace: the counts on closed workspaces in the
// sidebar and More, and the list shown before one is removed.

import { computed, readonly, ref, watch } from 'vue'
import type { MessageKey } from '@/i18n/keys'
import type { WorkspaceId } from '@/workspaces/registry'
import { useAccountStatus } from './useAccountStatus'
import { useClassroom } from './useClassroom'
import { useGuardianApprovals } from './useGuardianApprovals'
import { useInterviews } from './useInterviews'
import { useLocalApi } from './useLocalApi'
import { onProfileLocked } from './useProfiles'
import { useWorkspace } from './useWorkspace'

export interface PendingWork {
  /** Plural message taking `{count}`. */
  labelKey: MessageKey
  count: number
  to: string
}

const { invoke } = useLocalApi()
const { isAdded } = useWorkspace()
const submissions = ref(0)
const { waitingCount: childRequests, refreshFromChildren } = useGuardianApprovals()
let generation = 0
onProfileLocked(() => {
  generation += 1
  submissions.value = 0
})

const counts = computed<Record<WorkspaceId, number>>(() => ({
  learn: 0,
  teach: submissions.value,
  family: childRequests.value,
  hiring: 0,
}))

async function refreshSubmissions() {
  const asked = generation
  const waiting = await invoke<unknown[]>('instructor_inbox').then((items) => items.length, () => 0)
  if (asked === generation) submissions.value = waiting
}

/** Re-read the counts for the workspaces on this device. */
async function refresh() {
  await Promise.all([
    isAdded('teach') ? refreshSubmissions() : undefined,
    isAdded('family') && useAccountStatus().isParent.value ? refreshFromChildren() : undefined,
  ])
}

async function joinRequests(): Promise<PendingWork[]> {
  const { classrooms, loadClassrooms } = useClassroom()
  await loadClassrooms()
  const waiting = await Promise.all(classrooms.value
    .filter((c) => c.my_role === 'owner' || c.my_role === 'moderator')
    .map(async (c) => ({ id: c.id, count: await invoke<unknown[]>('classroom_list_join_requests', { classroomId: c.id }).then((r) => r.length, () => 0) })))
  const total = waiting.reduce((sum, c) => sum + c.count, 0)
  const open = waiting.filter((c) => c.count)
  return [{
    labelKey: 'workspaces.pending.joinRequests',
    count: total,
    to: open.length === 1 ? `/classrooms/${open[0]!.id}/requests` : '/classrooms',
  }]
}

/** Everything waiting in a workspace, by kind. What cannot be read is left out: it never blocks removal. */
async function pendingIn(ws: WorkspaceId): Promise<PendingWork[]> {
  let work: PendingWork[] = []
  if (ws === 'teach') {
    const [classes] = await Promise.all([joinRequests().catch(() => []), refreshSubmissions()])
    work = [{ labelKey: 'workspaces.pending.submissions', count: submissions.value, to: '/instructor/inbox' }, ...classes]
  } else if (ws === 'family') {
    await refreshFromChildren()
    work = [{ labelKey: 'workspaces.pending.childRequests', count: childRequests.value, to: '/guardian?tab=alerts' }]
  } else if (ws === 'hiring') {
    const interviews = await useInterviews().listInterviews().catch(() => [])
    const open = interviews.filter((i) => i.status !== 'completed')
    work = [{ labelKey: 'workspaces.pending.interviews', count: open.length, to: '/interviews' }]
  }
  return work.filter((item) => item.count > 0)
}

export function useWorkspacePending() {
  return { counts, submissions: readonly(submissions), refresh, pendingIn }
}

/** Keep the counts fresh while the person moves around, so acting on an item clears it promptly. */
export function useLivePendingCounts(path: () => string) {
  const { added } = useWorkspace()
  const { isParent } = useAccountStatus()
  watch([path, added, isParent], () => void refresh(), { immediate: true })
}

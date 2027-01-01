// Which workspaces this device has, and which one is open.
//
// `workspace.added` and `workspace.current` belong to the device; the
// highlight chosen for each workspace follows the person.

import { computed, ref } from 'vue'
import type { RouteMeta } from 'vue-router'
import { isWorkspaceId, WORKSPACE_IDS, WORKSPACES, type WorkspaceId } from '@/workspaces/registry'
import { useAccountStatus } from './useAccountStatus'
import { onProfileLocked } from './useProfiles'
import { useSetting } from './useSettings'

const addedSetting = useSetting<string[]>('workspace.added')
const currentSetting = useSetting<string>('workspace.current')
const declinedSetting = useSetting<string[]>('workspace.offers_declined')

const storedIds = (raw: unknown) =>
  Array.isArray(raw) ? raw.filter((id): id is string => typeof id === 'string') : []

/** Added beyond Learn, in the order they were added. Ids from a newer build are skipped here and kept in the setting. */
const extras = computed<WorkspaceId[]>(() =>
  [...new Set(storedIds(addedSetting.ref.value).filter(isWorkspaceId))].filter((id) => id !== 'learn'))
const added = computed<WorkspaceId[]>(() => WORKSPACE_IDS.filter((id) => id === 'learn' || extras.value.includes(id)))
const isAdded = (id: WorkspaceId) => added.value.includes(id)

/** Chosen since unlock, ahead of the setting so the colour and menu change with the screen. */
const opened = ref<WorkspaceId | null>(null)
const current = computed<WorkspaceId>(() => {
  const id = opened.value ?? currentSetting.ref.value
  return isWorkspaceId(id) && isAdded(id) ? id : 'learn'
})

onProfileLocked(() => { opened.value = null })

function open(id: WorkspaceId) {
  if (!isAdded(id) || current.value === id) return
  opened.value = id
  void currentSetting.set(id).catch(() => { /* The choice still holds until the app closes. */ })
}

/** Follow a screen to its workspace. One that is not added is shown in Learn. */
function follow(screen: Pick<RouteMeta, 'workspace' | 'alsoIn'>) {
  const owner = screen.workspace
  if (owner === 'core' || owner === current.value || screen.alsoIn?.includes(current.value)) return
  open(isAdded(owner) ? owner : 'learn')
}

async function add(id: WorkspaceId) {
  const role = WORKSPACES[id].role
  const account = useAccountStatus()
  // Onboarding gives a new profile its roles, so read them before asking for one.
  if (role && !account.loaded.value) await account.refreshAccountStatus()
  if (role && !account.hasRole(role)) await account.setAccountRoles([...account.roles.value, role])
  if (!isAdded(id)) await addedSetting.set([...storedIds(addedSetting.ref.value), id])
}

/** Changes the view only: the role, the work and the workspace's own settings stay. */
async function remove(id: WorkspaceId) {
  if (!isAdded(id) || id === 'learn') return
  await addedSetting.set(storedIds(addedSetting.ref.value).filter((stored) => stored !== id))
}

const offerDeclined = (id: WorkspaceId) => storedIds(declinedSetting.ref.value).includes(id)
async function declineOffer(id: WorkspaceId) {
  if (!offerDeclined(id)) await declinedSetting.set([...storedIds(declinedSetting.ref.value), id])
}

export function useWorkspace() {
  return { current, added, extras, isAdded, open, follow, add, remove, offerDeclined, declineOffer }
}

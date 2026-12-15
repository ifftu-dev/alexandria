import { computed } from 'vue'
import { onProfileLocked } from './useProfiles'
import { useSetting, useSettings } from './useSettings'

export const ALL_LEARNING_WORKSPACE_ID = 'all'

export const WORKSPACES_LIST_KEY = 'workspaces.list'
export const WORKSPACES_ACTIVE_ID_KEY = 'workspaces.active_id'

export type WorkspaceColor = 'indigo' | 'emerald' | 'amber' | 'rose' | 'sky' | 'violet'

export const WORKSPACE_COLORS: readonly WorkspaceColor[] = [
  'indigo',
  'emerald',
  'amber',
  'rose',
  'sky',
  'violet',
]

export const WORKSPACE_COLOR_SWATCH: Record<WorkspaceColor, string> = {
  indigo: 'rgb(79, 70, 229)',
  emerald: 'rgb(5, 150, 105)',
  amber: 'rgb(217, 119, 6)',
  rose: 'rgb(225, 29, 72)',
  sky: 'rgb(2, 132, 199)',
  violet: 'rgb(124, 58, 237)',
}

export interface PrivateWorkspace {
  id: string
  name: string
  description: string
  color: WorkspaceColor
  course_ids: string[]
  goal_ids: string[]
  classroom_ids: string[]
  created_at: string
}

const VALID_COLORS = new Set<WorkspaceColor>(WORKSPACE_COLORS)

// Module-level serialized mutation queue, isolated per profile session so
// rapid edits never clobber each other and a locked/switched profile can
// never accept a queued write from the previous profile.
let sessionGeneration = 0
let writeQueue: Promise<void> = Promise.resolve()

onProfileLocked(() => {
  sessionGeneration++
  writeQueue = Promise.resolve()
})

function enqueueWorkspaceWrite<T>(operation: () => Promise<T>): Promise<T> {
  const gen = sessionGeneration
  const prev = writeQueue
  const run = prev
    .catch(() => undefined)
    .then(async () => {
      if (gen !== sessionGeneration) {
        throw new Error('Workspace update aborted because the active profile changed')
      }
      return operation()
    })

  const settled = run.then(
    () => undefined,
    () => undefined,
  )
  writeQueue = settled
  return run
}

function isWorkspaceColor(value: unknown): value is WorkspaceColor {
  return typeof value === 'string' && VALID_COLORS.has(value as WorkspaceColor)
}

function normalizeIdList(raw: unknown): string[] {
  if (!Array.isArray(raw)) return []
  const seen = new Set<string>()
  const out: string[] = []
  for (const item of raw) {
    if (typeof item !== 'string') continue
    const trimmed = item.trim()
    if (!trimmed || seen.has(trimmed)) continue
    seen.add(trimmed)
    out.push(trimmed)
  }
  return out
}

function normalizeWorkspace(raw: unknown): PrivateWorkspace | null {
  if (!raw || typeof raw !== 'object') return null
  const o = raw as Record<string, unknown>
  const id = typeof o.id === 'string' ? o.id.trim() : ''
  const name = typeof o.name === 'string' ? o.name.trim() : ''
  if (!id || id === ALL_LEARNING_WORKSPACE_ID || !name) return null
  const color: WorkspaceColor = isWorkspaceColor(o.color) ? o.color : 'indigo'

  return {
    id,
    name,
    description: typeof o.description === 'string' ? o.description.trim() : '',
    color,
    course_ids: normalizeIdList(o.course_ids),
    goal_ids: normalizeIdList(o.goal_ids),
    classroom_ids: normalizeIdList(o.classroom_ids),
    created_at: typeof o.created_at === 'string' ? o.created_at : new Date().toISOString(),
  }
}

export function normalizeWorkspaceList(raw: unknown): PrivateWorkspace[] {
  if (!Array.isArray(raw)) return []
  const seen = new Set<string>()
  const workspaces: PrivateWorkspace[] = []
  for (const item of raw) {
    const ws = normalizeWorkspace(item)
    if (ws && !seen.has(ws.id)) {
      seen.add(ws.id)
      workspaces.push(ws)
    }
  }
  return workspaces
}

function randomIdSuffix(): string {
  const c = globalThis.crypto
  if (c && typeof c.randomUUID === 'function') {
    return c.randomUUID().replace(/-/g, '').slice(0, 8)
  }
  return `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 6)}`
}

function makeWorkspaceId(name: string, disallowedIds: Set<string>): string {
  const slug =
    name
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, '-')
      .replace(/^-|-$/g, '')
      .slice(0, 24) || 'workspace'
  let candidate = `ws-${slug}-${randomIdSuffix()}`
  while (disallowedIds.has(candidate) || candidate === ALL_LEARNING_WORKSPACE_ID) {
    candidate = `ws-${slug}-${randomIdSuffix()}`
  }
  return candidate
}

export function useWorkspaces() {
  const settingsStore = useSettings()
  const listSetting = useSetting<PrivateWorkspace[]>(WORKSPACES_LIST_KEY)
  const activeSetting = useSetting<string>(WORKSPACES_ACTIVE_ID_KEY)

  const listEntry = computed(() => settingsStore.byKey.value.get(WORKSPACES_LIST_KEY) ?? null)
  const activeEntry = computed(() => settingsStore.byKey.value.get(WORKSPACES_ACTIVE_ID_KEY) ?? null)

  const loading = computed(
    () =>
      settingsStore.loading.value ||
      (!settingsStore.ready.value && (listEntry.value === null || activeEntry.value === null)),
  )
  const available = computed(
    () => listEntry.value !== null && activeEntry.value !== null && !loading.value,
  )

  const customWorkspaces = computed<PrivateWorkspace[]>(() =>
    listEntry.value ? normalizeWorkspaceList(listSetting.ref.value) : [],
  )

  const activeWorkspaceId = computed<string>(() => {
    if (!activeEntry.value) return ALL_LEARNING_WORKSPACE_ID
    const id = activeSetting.ref.value ?? ALL_LEARNING_WORKSPACE_ID
    if (id === ALL_LEARNING_WORKSPACE_ID) return ALL_LEARNING_WORKSPACE_ID
    return customWorkspaces.value.some((w) => w.id === id) ? id : ALL_LEARNING_WORKSPACE_ID
  })

  const activeWorkspace = computed<PrivateWorkspace | null>(() => {
    if (activeWorkspaceId.value === ALL_LEARNING_WORKSPACE_ID) return null
    return customWorkspaces.value.find((w) => w.id === activeWorkspaceId.value) ?? null
  })

  const isFiltered = computed<boolean>(() => activeWorkspace.value !== null)

  function ensureKeyAvailable(key: string): void {
    if (settingsStore.loading.value) {
      throw new Error(`Setting "${key}" is still loading`)
    }
    if (!settingsStore.byKey.value.has(key)) {
      throw new Error(`Setting "${key}" is not available`)
    }
  }

  async function initialize(): Promise<void> {
    await settingsStore.initialize()
  }

  async function switchWorkspace(id: string): Promise<void> {
    await enqueueWorkspaceWrite(async () => {
      ensureKeyAvailable(WORKSPACES_ACTIVE_ID_KEY)
      if (id === ALL_LEARNING_WORKSPACE_ID) {
        await activeSetting.set(ALL_LEARNING_WORKSPACE_ID)
        return
      }
      if (customWorkspaces.value.some((w) => w.id === id)) {
        await activeSetting.set(id)
      }
    })
  }

  async function createWorkspace(input: {
    name: string
    description?: string
    color?: WorkspaceColor
    course_ids?: string[]
    goal_ids?: string[]
    classroom_ids?: string[]
  }): Promise<PrivateWorkspace | null> {
    const name = input.name.trim()
    if (!name) return null
    return enqueueWorkspaceWrite(async () => {
      ensureKeyAvailable(WORKSPACES_LIST_KEY)
      const existing = customWorkspaces.value
      const disallowed = new Set(existing.map((w) => w.id))
      if (typeof activeSetting.ref.value === 'string' && activeSetting.ref.value) {
        disallowed.add(activeSetting.ref.value)
      }
      const id = makeWorkspaceId(name, disallowed)
      const created: PrivateWorkspace = {
        id,
        name,
        description: input.description?.trim() ?? '',
        color: isWorkspaceColor(input.color) ? input.color : 'indigo',
        course_ids: normalizeIdList(input.course_ids),
        goal_ids: normalizeIdList(input.goal_ids),
        classroom_ids: normalizeIdList(input.classroom_ids),
        created_at: new Date().toISOString(),
      }
      await listSetting.set([...existing, created])
      return created
    })
  }

  async function updateWorkspace(
    id: string,
    patch: Partial<Pick<PrivateWorkspace, 'name' | 'description' | 'color' | 'course_ids' | 'goal_ids' | 'classroom_ids'>>,
  ): Promise<PrivateWorkspace | null> {
    return enqueueWorkspaceWrite(async () => {
      ensureKeyAvailable(WORKSPACES_LIST_KEY)
      const existing = customWorkspaces.value
      const target = existing.find((w) => w.id === id)
      if (!target) return null
      const name = patch.name !== undefined ? patch.name.trim() || target.name : target.name
      const updated: PrivateWorkspace = {
        ...target,
        name,
        description: patch.description !== undefined ? patch.description.trim() : target.description,
        color: isWorkspaceColor(patch.color) ? patch.color : target.color,
        course_ids: patch.course_ids !== undefined ? normalizeIdList(patch.course_ids) : target.course_ids,
        goal_ids: patch.goal_ids !== undefined ? normalizeIdList(patch.goal_ids) : target.goal_ids,
        classroom_ids: patch.classroom_ids !== undefined ? normalizeIdList(patch.classroom_ids) : target.classroom_ids,
      }
      const next = existing.map((w) => (w.id === id ? updated : w))
      await listSetting.set(next)
      return updated
    })
  }

  async function deleteWorkspace(id: string): Promise<void> {
    if (id === ALL_LEARNING_WORKSPACE_ID) return
    await enqueueWorkspaceWrite(async () => {
      ensureKeyAvailable(WORKSPACES_LIST_KEY)
      const existing = customWorkspaces.value
      const storedActiveId = activeSetting.ref.value
      const next = existing.filter((w) => w.id !== id)
      if (next.length !== existing.length) {
        await listSetting.set(next)
      }
      const shouldClearActive =
        storedActiveId === id ||
        (typeof storedActiveId === 'string' &&
          storedActiveId !== ALL_LEARNING_WORKSPACE_ID &&
          !next.some((w) => w.id === storedActiveId))
      if (shouldClearActive) {
        ensureKeyAvailable(WORKSPACES_ACTIVE_ID_KEY)
        await activeSetting.set(ALL_LEARNING_WORKSPACE_ID)
      }
    })
  }

  function includesCourse(courseId: string): boolean {
    const ws = activeWorkspace.value
    if (!ws) return true
    return ws.course_ids.includes(courseId)
  }

  function includesGoal(goalId: string): boolean {
    const ws = activeWorkspace.value
    if (!ws) return true
    return ws.goal_ids.includes(goalId)
  }

  function includesClassroom(classroomId: string): boolean {
    const ws = activeWorkspace.value
    if (!ws) return true
    return ws.classroom_ids.includes(classroomId)
  }

  return {
    customWorkspaces,
    activeWorkspaceId,
    activeWorkspace,
    isFiltered,
    ready: settingsStore.ready,
    loading,
    available,
    initialize,
    switchWorkspace,
    createWorkspace,
    updateWorkspace,
    deleteWorkspace,
    includesCourse,
    includesGoal,
    includesClassroom,
  }
}

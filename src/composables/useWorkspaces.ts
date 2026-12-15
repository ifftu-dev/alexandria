import { computed } from 'vue'
import { useSetting } from './useSettings'

export const ALL_LEARNING_WORKSPACE_ID = 'all'

export type WorkspaceColor = 'indigo' | 'emerald' | 'amber' | 'rose' | 'sky' | 'violet'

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

const VALID_COLORS = new Set<WorkspaceColor>(['indigo', 'emerald', 'amber', 'rose', 'sky', 'violet'])

function normalizeWorkspace(raw: unknown): PrivateWorkspace | null {
  if (!raw || typeof raw !== 'object') return null
  const o = raw as Record<string, unknown>
  const id = typeof o.id === 'string' ? o.id.trim() : ''
  const name = typeof o.name === 'string' ? o.name.trim() : ''
  if (!id || id === ALL_LEARNING_WORKSPACE_ID || !name) return null
  const color: WorkspaceColor =
    typeof o.color === 'string' && VALID_COLORS.has(o.color as WorkspaceColor)
      ? (o.color as WorkspaceColor)
      : 'indigo'
  const toIds = (v: unknown) =>
    Array.isArray(v) ? [...new Set(v.filter((x): x is string => typeof x === 'string' && x.length > 0))] : []

  return {
    id,
    name,
    description: typeof o.description === 'string' ? o.description.trim() : '',
    color,
    course_ids: toIds(o.course_ids),
    goal_ids: toIds(o.goal_ids),
    classroom_ids: toIds(o.classroom_ids),
    created_at: typeof o.created_at === 'string' ? o.created_at : new Date().toISOString(),
  }
}

export function normalizeWorkspaceList(raw: unknown): PrivateWorkspace[] {
  if (!Array.isArray(raw)) return []
  const seen = new Set<string>()
  const out: PrivateWorkspace[] = []
  for (const item of raw) {
    const ws = normalizeWorkspace(item)
    if (ws && !seen.has(ws.id)) {
      seen.add(ws.id)
      out.push(ws)
    }
  }
  return out
}

function makeWorkspaceId(name: string, existingIds: Set<string>): string {
  const slug = name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-|-$/g, '')
    .slice(0, 24) || 'workspace'
  let candidate = `ws-${slug}`
  let counter = 2
  while (existingIds.has(candidate) || candidate === ALL_LEARNING_WORKSPACE_ID) {
    candidate = `ws-${slug}-${counter++}`
  }
  return candidate
}

export function useWorkspaces() {
  const listSetting = useSetting<PrivateWorkspace[]>('workspaces.list')
  const activeSetting = useSetting<string>('workspaces.active_id')

  const customWorkspaces = computed<PrivateWorkspace[]>(() =>
    normalizeWorkspaceList(listSetting.ref.value),
  )

  const activeWorkspaceId = computed<string>(() => {
    const id = activeSetting.ref.value ?? ALL_LEARNING_WORKSPACE_ID
    if (id === ALL_LEARNING_WORKSPACE_ID) return ALL_LEARNING_WORKSPACE_ID
    return customWorkspaces.value.some((w) => w.id === id) ? id : ALL_LEARNING_WORKSPACE_ID
  })

  const activeWorkspace = computed<PrivateWorkspace | null>(() => {
    if (activeWorkspaceId.value === ALL_LEARNING_WORKSPACE_ID) return null
    return customWorkspaces.value.find((w) => w.id === activeWorkspaceId.value) ?? null
  })

  async function switchWorkspace(id: string): Promise<void> {
    if (id === ALL_LEARNING_WORKSPACE_ID) {
      await activeSetting.set(ALL_LEARNING_WORKSPACE_ID)
      return
    }
    if (customWorkspaces.value.some((w) => w.id === id)) {
      await activeSetting.set(id)
    }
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
    const existing = customWorkspaces.value
    const id = makeWorkspaceId(name, new Set(existing.map((w) => w.id)))
    const created: PrivateWorkspace = {
      id,
      name,
      description: input.description?.trim() ?? '',
      color: input.color && VALID_COLORS.has(input.color) ? input.color : 'indigo',
      course_ids: [...new Set(input.course_ids ?? [])],
      goal_ids: [...new Set(input.goal_ids ?? [])],
      classroom_ids: [...new Set(input.classroom_ids ?? [])],
      created_at: new Date().toISOString(),
    }
    await listSetting.set([...existing, created])
    return created
  }

  async function updateWorkspace(
    id: string,
    patch: Partial<Pick<PrivateWorkspace, 'name' | 'description' | 'color' | 'course_ids' | 'goal_ids' | 'classroom_ids'>>,
  ): Promise<void> {
    const existing = customWorkspaces.value
    const next = existing.map((w) => {
      if (w.id !== id) return w
      const name = patch.name !== undefined ? patch.name.trim() || w.name : w.name
      return {
        ...w,
        name,
        description: patch.description !== undefined ? patch.description.trim() : w.description,
        color: patch.color && VALID_COLORS.has(patch.color) ? patch.color : w.color,
        course_ids: patch.course_ids ? [...new Set(patch.course_ids)] : w.course_ids,
        goal_ids: patch.goal_ids ? [...new Set(patch.goal_ids)] : w.goal_ids,
        classroom_ids: patch.classroom_ids ? [...new Set(patch.classroom_ids)] : w.classroom_ids,
      }
    })
    await listSetting.set(next)
  }

  async function deleteWorkspace(id: string): Promise<void> {
    if (id === ALL_LEARNING_WORKSPACE_ID) return
    const next = customWorkspaces.value.filter((w) => w.id !== id)
    await listSetting.set(next)
    if (activeWorkspaceId.value === id) {
      await activeSetting.set(ALL_LEARNING_WORKSPACE_ID)
    }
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
    switchWorkspace,
    createWorkspace,
    updateWorkspace,
    deleteWorkspace,
    includesCourse,
    includesGoal,
    includesClassroom,
  }
}

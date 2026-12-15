<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, AppBadge, AppInput } from '@/components/ui'
import { useLocalApi } from '@/composables/useLocalApi'
import { useGoals } from '@/composables/useGoals'
import { useClassroom } from '@/composables/useClassroom'
import { useProfiles } from '@/composables/useProfiles'
import {
  ALL_LEARNING_WORKSPACE_ID,
  WORKSPACE_COLORS,
  WORKSPACE_COLOR_SWATCH,
  useWorkspaces,
  type PrivateWorkspace,
  type WorkspaceColor,
} from '@/composables/useWorkspaces'
import type { Course } from '@/types'

const { t } = useI18n()
const { invoke } = useLocalApi()
const { goals } = useGoals()
const { classrooms, lastError: classroomLastError, loadClassrooms } = useClassroom()
const { activeProfileId } = useProfiles()
const {
  customWorkspaces,
  activeWorkspaceId,
  available,
  initialize,
  switchWorkspace,
  createWorkspace,
  updateWorkspace,
  deleteWorkspace,
} = useWorkspaces()

const courses = ref<Course[]>([])
const settingsLoaded = ref(false)
const coursesLoaded = ref(false)
const classroomsLoaded = ref(false)
const settingsLoadError = ref(false)
const coursesLoadError = ref(false)
const classroomsLoadError = ref(false)
const actionError = ref<string | null>(null)

const newName = ref('')
const newDesc = ref('')
const newColor = ref<WorkspaceColor>('indigo')
const creating = ref(false)

const editingId = ref<string | null>(null)
const editName = ref('')
const editDesc = ref('')
const editColor = ref<WorkspaceColor>('indigo')
const editCourseIds = ref<string[]>([])
const editGoalIds = ref<string[]>([])
const editClassroomIds = ref<string[]>([])
const savingEdit = ref(false)
const deletingId = ref<string | null>(null)
const switchingId = ref<string | null>(null)

let loadSeq = 0

const courseIdSet = computed(() => new Set(courses.value.map((c) => c.id)))
const goalIdSet = computed(() => new Set(goals.value.map((g) => g.id)))
const classroomIdSet = computed(() => new Set(classrooms.value.map((c) => c.id)))

function validCourseIds(ids: string[]): string[] {
  if (!coursesLoaded.value || coursesLoadError.value) return ids
  return ids.filter((id) => courseIdSet.value.has(id))
}

function validGoalIds(ids: string[]): string[] {
  if (!settingsLoaded.value || settingsLoadError.value) return ids
  return ids.filter((id) => goalIdSet.value.has(id))
}

function validClassroomIds(ids: string[]): string[] {
  if (!classroomsLoaded.value || classroomsLoadError.value) return ids
  return ids.filter((id) => classroomIdSet.value.has(id))
}

const editingWorkspace = computed<PrivateWorkspace | null>(
  () => customWorkspaces.value.find((w) => w.id === editingId.value) ?? null,
)

const editingStaleCount = computed<number>(() => {
  const ws = editingWorkspace.value
  if (!ws) return 0
  const staleCourses =
    coursesLoaded.value && !coursesLoadError.value
      ? ws.course_ids.filter((id) => !courseIdSet.value.has(id)).length
      : 0
  const staleGoals =
    settingsLoaded.value && !settingsLoadError.value
      ? ws.goal_ids.filter((id) => !goalIdSet.value.has(id)).length
      : 0
  const staleClassrooms =
    classroomsLoaded.value && !classroomsLoadError.value
      ? ws.classroom_ids.filter((id) => !classroomIdSet.value.has(id)).length
      : 0
  return staleCourses + staleGoals + staleClassrooms
})

function resetLocalState(): void {
  courses.value = []
  settingsLoaded.value = false
  coursesLoaded.value = false
  classroomsLoaded.value = false
  settingsLoadError.value = false
  coursesLoadError.value = false
  classroomsLoadError.value = false
  actionError.value = null
  editingId.value = null
  editName.value = ''
  editDesc.value = ''
  editColor.value = 'indigo'
  editCourseIds.value = []
  editGoalIds.value = []
  editClassroomIds.value = []
  newName.value = ''
  newDesc.value = ''
  newColor.value = 'indigo'
}

async function loadPanelData(): Promise<void> {
  const seq = ++loadSeq
  settingsLoadError.value = false
  coursesLoadError.value = false
  classroomsLoadError.value = false

  const settingsPromise = initialize()
    .then(() => {
      if (seq !== loadSeq) return
      settingsLoaded.value = true
      if (editingId.value) {
        editGoalIds.value = validGoalIds(editGoalIds.value)
      }
    })
    .catch(() => {
      if (seq !== loadSeq) return
      settingsLoadError.value = true
    })

  const coursesPromise = invoke<Course[]>('list_courses')
    .then((loaded) => {
      if (seq !== loadSeq) return
      courses.value = loaded
      coursesLoaded.value = true
      if (editingId.value) {
        editCourseIds.value = validCourseIds(editCourseIds.value)
      }
    })
    .catch(() => {
      if (seq !== loadSeq) return
      courses.value = []
      coursesLoadError.value = true
    })

  const classroomsPromise = loadClassrooms()
    .then(() => {
      if (seq !== loadSeq) return
      if (classroomLastError.value) {
        classroomsLoadError.value = true
      } else {
        classroomsLoaded.value = true
        if (editingId.value) {
          editClassroomIds.value = validClassroomIds(editClassroomIds.value)
        }
      }
    })
    .catch(() => {
      if (seq !== loadSeq) return
      classroomsLoadError.value = true
    })

  await Promise.all([settingsPromise, coursesPromise, classroomsPromise])
}

onMounted(() => {
  void loadPanelData()
})

watch(activeProfileId, (nextProfileId, prevProfileId) => {
  if (nextProfileId === prevProfileId) return
  loadSeq++
  resetLocalState()
  if (nextProfileId !== null) {
    void loadPanelData()
  }
})

watch(customWorkspaces, (list) => {
  if (editingId.value && !list.some((w) => w.id === editingId.value)) {
    editingId.value = null
  }
})

async function handleSwitch(id: string) {
  if (switchingId.value) return
  actionError.value = null
  switchingId.value = id
  try {
    await switchWorkspace(id)
  } catch {
    actionError.value = t('settings.workspaces.actionError')
  } finally {
    switchingId.value = null
  }
}

async function handleCreate() {
  if (!newName.value.trim() || creating.value) return
  actionError.value = null
  creating.value = true
  try {
    const created = await createWorkspace({
      name: newName.value,
      description: newDesc.value,
      color: newColor.value,
    })
    if (created) {
      newName.value = ''
      newDesc.value = ''
      await switchWorkspace(created.id)
      startEdit(created)
    }
  } catch {
    actionError.value = t('settings.workspaces.actionError')
  } finally {
    creating.value = false
  }
}

function startEdit(ws: PrivateWorkspace) {
  actionError.value = null
  editingId.value = ws.id
  editName.value = ws.name
  editDesc.value = ws.description
  editColor.value = ws.color
  editCourseIds.value = [...validCourseIds(ws.course_ids)]
  editGoalIds.value = [...validGoalIds(ws.goal_ids)]
  editClassroomIds.value = [...validClassroomIds(ws.classroom_ids)]
}

function toggleId(list: string[], id: string): string[] {
  return list.includes(id) ? list.filter((x) => x !== id) : [...list, id]
}

async function saveEdit() {
  if (!editingId.value || !editName.value.trim() || savingEdit.value) return
  const current = editingWorkspace.value
  if (!current) {
    editingId.value = null
    return
  }
  actionError.value = null
  savingEdit.value = true
  try {
    const nextCourseIds =
      coursesLoaded.value && !coursesLoadError.value
        ? validCourseIds(editCourseIds.value)
        : current.course_ids
    const nextGoalIds =
      settingsLoaded.value && !settingsLoadError.value
        ? validGoalIds(editGoalIds.value)
        : current.goal_ids
    const nextClassroomIds =
      classroomsLoaded.value && !classroomsLoadError.value
        ? validClassroomIds(editClassroomIds.value)
        : current.classroom_ids

    const updated = await updateWorkspace(editingId.value, {
      name: editName.value,
      description: editDesc.value,
      color: editColor.value,
      course_ids: nextCourseIds,
      goal_ids: nextGoalIds,
      classroom_ids: nextClassroomIds,
    })
    if (updated) {
      editingId.value = null
    } else {
      editingId.value = null
      actionError.value = t('settings.workspaces.actionError')
    }
  } catch {
    actionError.value = t('settings.workspaces.actionError')
  } finally {
    savingEdit.value = false
  }
}

async function handleDelete(ws: PrivateWorkspace) {
  if (deletingId.value) return
  actionError.value = null
  deletingId.value = ws.id
  try {
    await deleteWorkspace(ws.id)
    if (editingId.value === ws.id) editingId.value = null
  } catch {
    actionError.value = t('settings.workspaces.actionError')
  } finally {
    deletingId.value = null
  }
}
</script>

<template>
  <div class="space-y-5" data-settings-group="workspaces">
    <div>
      <h4 class="settings-group-title">{{ t('settings.workspaces.title') }}</h4>
      <p class="text-xs text-muted-foreground">{{ t('settings.workspaces.subtitle') }}</p>
    </div>

    <p class="rounded-lg border border-border/70 bg-muted/30 px-3 py-2 text-xs text-muted-foreground">
      {{ t('settings.workspaces.sameDataNote') }}
    </p>

    <div
      v-if="settingsLoadError"
      role="alert"
      data-testid="workspace-settings-error"
      class="flex flex-wrap items-center justify-between gap-2 rounded-lg border border-destructive/30 bg-destructive/10 px-3 py-2 text-xs text-destructive"
    >
      <span>{{ t('settings.workspaces.loadSettingsError') }}</span>
      <AppButton variant="outline" size="xs" data-testid="workspace-retry-btn" @click="loadPanelData">
        {{ t('common.actions.retry') }}
      </AppButton>
    </div>

    <div
      v-if="actionError"
      role="alert"
      data-testid="workspace-action-error"
      class="rounded-lg border border-destructive/30 bg-destructive/10 px-3 py-2 text-xs text-destructive"
    >
      {{ actionError }}
    </div>

    <!-- Default immutable workspace: All Learning -->
    <div
      class="flex flex-wrap items-center justify-between gap-3 rounded-xl border bg-card p-4"
      :class="activeWorkspaceId === ALL_LEARNING_WORKSPACE_ID ? 'border-primary' : 'border-border'"
      data-testid="workspace-card-all"
    >
      <div class="min-w-0">
        <div class="flex items-center gap-2">
          <span class="text-sm font-semibold text-foreground">{{ t('settings.workspaces.allLearning') }}</span>
          <AppBadge v-if="activeWorkspaceId === ALL_LEARNING_WORKSPACE_ID" variant="primary">
            {{ t('settings.workspaces.activeLabel') }}
          </AppBadge>
        </div>
        <p class="text-xs text-muted-foreground mt-0.5">{{ t('settings.workspaces.allLearningDesc') }}</p>
      </div>
      <AppButton
        v-if="activeWorkspaceId !== ALL_LEARNING_WORKSPACE_ID"
        variant="outline"
        size="xs"
        :disabled="!available || switchingId !== null"
        data-testid="workspace-switch-all"
        @click="handleSwitch(ALL_LEARNING_WORKSPACE_ID)"
      >
        {{ t('settings.workspaces.switchLabel') }}
      </AppButton>
    </div>

    <!-- Custom private workspaces -->
    <div v-if="customWorkspaces.length === 0" class="rounded-xl border border-dashed border-border p-4 text-xs text-muted-foreground">
      {{ t('settings.workspaces.emptyCustom') }}
    </div>

    <div v-else class="space-y-3">
      <div
        v-for="ws in customWorkspaces"
        :key="ws.id"
        class="rounded-xl border bg-card p-4 space-y-3"
        :class="activeWorkspaceId === ws.id ? 'border-primary' : 'border-border'"
        :data-testid="`workspace-card-${ws.id}`"
      >
        <div class="flex flex-wrap items-start justify-between gap-3">
          <div class="min-w-0">
            <div class="flex items-center gap-2">
              <span class="h-2.5 w-2.5 rounded-full shrink-0" :style="{ backgroundColor: WORKSPACE_COLOR_SWATCH[ws.color] }" />
              <span class="text-sm font-semibold text-foreground">{{ ws.name }}</span>
              <AppBadge v-if="activeWorkspaceId === ws.id" variant="primary">
                {{ t('settings.workspaces.activeLabel') }}
              </AppBadge>
            </div>
            <p v-if="ws.description" class="text-xs text-muted-foreground mt-0.5">{{ ws.description }}</p>
            <p class="text-[11px] text-muted-foreground mt-1">
              {{ t('settings.workspaces.includedCourses', { count: validCourseIds(ws.course_ids).length }) }} ·
              {{ t('settings.workspaces.includedGoals', { count: validGoalIds(ws.goal_ids).length }) }} ·
              {{ t('settings.workspaces.includedClassrooms', { count: validClassroomIds(ws.classroom_ids).length }) }}
            </p>
          </div>
          <div class="flex flex-wrap items-center gap-1.5">
            <AppButton
              v-if="activeWorkspaceId !== ws.id"
              variant="outline"
              size="xs"
              :disabled="!available || switchingId !== null"
              :data-testid="`workspace-switch-${ws.id}`"
              @click="handleSwitch(ws.id)"
            >
              {{ t('settings.workspaces.switchLabel') }}
            </AppButton>
            <AppButton
              variant="ghost"
              size="xs"
              :data-testid="`workspace-manage-${ws.id}`"
              @click="editingId === ws.id ? (editingId = null) : startEdit(ws)"
            >
              {{ t('settings.workspaces.manageItems') }}
            </AppButton>
            <AppButton
              variant="danger"
              size="xs"
              :disabled="!available || deletingId !== null"
              :loading="deletingId === ws.id"
              :data-testid="`workspace-delete-${ws.id}`"
              @click="handleDelete(ws)"
            >
              {{ t('settings.workspaces.deleteAction') }}
            </AppButton>
          </div>
        </div>

        <!-- Inline item membership & rename editor -->
        <div v-if="editingId === ws.id" class="space-y-4 border-t border-border/60 pt-3">
          <div class="grid gap-3 sm:grid-cols-2">
            <div>
              <label class="block text-xs font-medium text-foreground mb-1">{{ t('settings.workspaces.nameLabel') }}</label>
              <AppInput v-model="editName" data-testid="workspace-edit-name" />
            </div>
            <div>
              <label class="block text-xs font-medium text-foreground mb-1">{{ t('settings.workspaces.descLabel') }}</label>
              <AppInput v-model="editDesc" data-testid="workspace-edit-desc" />
            </div>
          </div>

          <div class="flex items-center gap-2">
            <span class="text-xs text-muted-foreground">{{ t('settings.workspaces.colorLabel') }}</span>
            <button
              v-for="c in WORKSPACE_COLORS"
              :key="c"
              type="button"
              class="h-5 w-5 rounded-full border-2 transition-transform"
              :class="editColor === c ? 'border-foreground scale-110' : 'border-transparent'"
              :style="{ backgroundColor: WORKSPACE_COLOR_SWATCH[c] }"
              :aria-label="t(`settings.appearance.accents.${c}`)"
              @click="editColor = c"
            />
          </div>

          <p
            v-if="editingStaleCount > 0"
            data-testid="workspace-stale-items-note"
            class="rounded-lg border border-border/70 bg-muted/30 px-3 py-2 text-xs text-muted-foreground"
          >
            {{ t('settings.workspaces.staleItemsNote', { count: editingStaleCount }) }}
          </p>

          <div class="grid gap-4 md:grid-cols-3">
            <!-- Courses -->
            <div class="space-y-1.5" data-testid="workspace-edit-courses">
              <span class="block text-xs font-semibold text-muted-foreground">
                {{ t('settings.workspaces.includedCourses', { count: editCourseIds.length }) }}
              </span>
              <div v-if="coursesLoadError" class="space-y-1.5" data-testid="workspace-courses-error">
                <p class="text-xs text-destructive">{{ t('settings.workspaces.loadItemsError') }}</p>
                <AppButton variant="outline" size="xs" @click="loadPanelData">
                  {{ t('common.actions.retry') }}
                </AppButton>
              </div>
              <p v-else-if="courses.length === 0" class="text-xs text-muted-foreground">
                {{ t('settings.workspaces.noItemsAvailable') }}
              </p>
              <label
                v-for="c in courses"
                v-else
                :key="c.id"
                class="flex items-center gap-2 text-xs text-foreground cursor-pointer"
              >
                <input
                  type="checkbox"
                  :checked="editCourseIds.includes(c.id)"
                  @change="editCourseIds = toggleId(editCourseIds, c.id)"
                >
                <span class="truncate">{{ c.title }}</span>
              </label>
            </div>

            <!-- Goals -->
            <div class="space-y-1.5" data-testid="workspace-edit-goals">
              <span class="block text-xs font-semibold text-muted-foreground">
                {{ t('settings.workspaces.includedGoals', { count: editGoalIds.length }) }}
              </span>
              <div v-if="settingsLoadError" class="space-y-1.5" data-testid="workspace-goals-error">
                <p class="text-xs text-destructive">{{ t('settings.workspaces.loadItemsError') }}</p>
                <AppButton variant="outline" size="xs" @click="loadPanelData">
                  {{ t('common.actions.retry') }}
                </AppButton>
              </div>
              <p v-else-if="goals.length === 0" class="text-xs text-muted-foreground">
                {{ t('settings.workspaces.noItemsAvailable') }}
              </p>
              <label
                v-for="g in goals"
                v-else
                :key="g.id"
                class="flex items-center gap-2 text-xs text-foreground cursor-pointer"
              >
                <input
                  type="checkbox"
                  :checked="editGoalIds.includes(g.id)"
                  @change="editGoalIds = toggleId(editGoalIds, g.id)"
                >
                <span class="truncate">{{ g.label }}</span>
              </label>
            </div>

            <!-- Classrooms -->
            <div class="space-y-1.5" data-testid="workspace-edit-classrooms">
              <span class="block text-xs font-semibold text-muted-foreground">
                {{ t('settings.workspaces.includedClassrooms', { count: editClassroomIds.length }) }}
              </span>
              <div v-if="classroomsLoadError" class="space-y-1.5" data-testid="workspace-classrooms-error">
                <p class="text-xs text-destructive">{{ t('settings.workspaces.loadItemsError') }}</p>
                <AppButton variant="outline" size="xs" @click="loadPanelData">
                  {{ t('common.actions.retry') }}
                </AppButton>
              </div>
              <p v-else-if="classrooms.length === 0" class="text-xs text-muted-foreground">
                {{ t('settings.workspaces.noItemsAvailable') }}
              </p>
              <label
                v-for="cl in classrooms"
                v-else
                :key="cl.id"
                class="flex items-center gap-2 text-xs text-foreground cursor-pointer"
              >
                <input
                  type="checkbox"
                  :checked="editClassroomIds.includes(cl.id)"
                  @change="editClassroomIds = toggleId(editClassroomIds, cl.id)"
                >
                <span class="truncate">{{ cl.name }}</span>
              </label>
            </div>
          </div>

          <div class="flex justify-end gap-2">
            <AppButton variant="outline" size="xs" @click="editingId = null">
              {{ t('settings.workspaces.cancel') }}
            </AppButton>
            <AppButton
              size="xs"
              :disabled="!available || !editName.trim() || savingEdit"
              :loading="savingEdit"
              data-testid="workspace-save-btn"
              @click="saveEdit"
            >
              {{ t('settings.workspaces.saveChanges') }}
            </AppButton>
          </div>
        </div>
      </div>
    </div>

    <!-- Create workspace form -->
    <div class="rounded-xl border border-border bg-card p-4 space-y-3">
      <h5 class="text-sm font-semibold text-foreground">{{ t('settings.workspaces.createTitle') }}</h5>
      <div class="grid gap-3 sm:grid-cols-2">
        <div>
          <label for="ws-new-name" class="block text-xs font-medium text-foreground mb-1">{{ t('settings.workspaces.nameLabel') }}</label>
          <AppInput
            id="ws-new-name"
            v-model="newName"
            :placeholder="t('settings.workspaces.namePlaceholder')"
            data-testid="workspace-name-input"
          />
        </div>
        <div>
          <label for="ws-new-desc" class="block text-xs font-medium text-foreground mb-1">{{ t('settings.workspaces.descLabel') }}</label>
          <AppInput
            id="ws-new-desc"
            v-model="newDesc"
            :placeholder="t('settings.workspaces.descPlaceholder')"
          />
        </div>
      </div>
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div class="flex items-center gap-2">
          <span class="text-xs text-muted-foreground">{{ t('settings.workspaces.colorLabel') }}</span>
          <button
            v-for="c in WORKSPACE_COLORS"
            :key="c"
            type="button"
            class="h-5 w-5 rounded-full border-2 transition-transform"
            :class="newColor === c ? 'border-foreground scale-110' : 'border-transparent'"
            :style="{ backgroundColor: WORKSPACE_COLOR_SWATCH[c] }"
            :aria-label="t(`settings.appearance.accents.${c}`)"
            @click="newColor = c"
          />
        </div>
        <AppButton
          size="sm"
          :disabled="!available || !newName.trim() || creating"
          :loading="creating"
          data-testid="workspace-create-btn"
          @click="handleCreate"
        >
          {{ t('settings.workspaces.createAction') }}
        </AppButton>
      </div>
    </div>
  </div>
</template>

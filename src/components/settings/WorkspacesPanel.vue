<script setup lang="ts">
import { onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, AppBadge, AppInput } from '@/components/ui'
import { useLocalApi } from '@/composables/useLocalApi'
import { useGoals } from '@/composables/useGoals'
import { useClassroom } from '@/composables/useClassroom'
import {
  ALL_LEARNING_WORKSPACE_ID,
  useWorkspaces,
  type PrivateWorkspace,
  type WorkspaceColor,
} from '@/composables/useWorkspaces'
import type { Course } from '@/types'

const { t } = useI18n()
const { invoke } = useLocalApi()
const { goals } = useGoals()
const { classrooms, loadClassrooms } = useClassroom()
const {
  customWorkspaces,
  activeWorkspaceId,
  switchWorkspace,
  createWorkspace,
  updateWorkspace,
  deleteWorkspace,
} = useWorkspaces()

const COLORS: readonly WorkspaceColor[] = ['indigo', 'emerald', 'amber', 'rose', 'sky', 'violet']
const COLOR_SWATCH: Record<WorkspaceColor, string> = {
  indigo: 'rgb(79, 70, 229)',
  emerald: 'rgb(5, 150, 105)',
  amber: 'rgb(217, 119, 6)',
  rose: 'rgb(225, 29, 72)',
  sky: 'rgb(2, 132, 199)',
  violet: 'rgb(124, 58, 237)',
}

const courses = ref<Course[]>([])
const newName = ref('')
const newDesc = ref('')
const newColor = ref<WorkspaceColor>('indigo')
const creating = ref(false)

const editingId = ref<string | null>(null)
const editName = ref('')
const editDesc = ref('')
const editCourseIds = ref<string[]>([])
const editGoalIds = ref<string[]>([])
const editClassroomIds = ref<string[]>([])
const savingEdit = ref(false)

onMounted(async () => {
  try {
    courses.value = await invoke<Course[]>('list_courses')
  } catch {
    courses.value = []
  }
  try {
    await loadClassrooms()
  } catch {
    /* ignore when offline or locked */
  }
})

async function handleCreate() {
  if (!newName.value.trim()) return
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
  } finally {
    creating.value = false
  }
}

function startEdit(ws: PrivateWorkspace) {
  editingId.value = ws.id
  editName.value = ws.name
  editDesc.value = ws.description
  editCourseIds.value = [...ws.course_ids]
  editGoalIds.value = [...ws.goal_ids]
  editClassroomIds.value = [...ws.classroom_ids]
}

function toggleId(list: string[], id: string): string[] {
  return list.includes(id) ? list.filter((x) => x !== id) : [...list, id]
}

async function saveEdit() {
  if (!editingId.value) return
  savingEdit.value = true
  try {
    await updateWorkspace(editingId.value, {
      name: editName.value,
      description: editDesc.value,
      course_ids: editCourseIds.value,
      goal_ids: editGoalIds.value,
      classroom_ids: editClassroomIds.value,
    })
    editingId.value = null
  } finally {
    savingEdit.value = false
  }
}

async function handleDelete(ws: PrivateWorkspace) {
  await deleteWorkspace(ws.id)
  if (editingId.value === ws.id) editingId.value = null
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
        data-testid="workspace-switch-all"
        @click="switchWorkspace(ALL_LEARNING_WORKSPACE_ID)"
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
              <span class="h-2.5 w-2.5 rounded-full shrink-0" :style="{ backgroundColor: COLOR_SWATCH[ws.color] }" />
              <span class="text-sm font-semibold text-foreground">{{ ws.name }}</span>
              <AppBadge v-if="activeWorkspaceId === ws.id" variant="primary">
                {{ t('settings.workspaces.activeLabel') }}
              </AppBadge>
            </div>
            <p v-if="ws.description" class="text-xs text-muted-foreground mt-0.5">{{ ws.description }}</p>
            <p class="text-[11px] text-muted-foreground mt-1">
              {{ t('settings.workspaces.includedCourses', { count: ws.course_ids.length }) }} ·
              {{ t('settings.workspaces.includedGoals', { count: ws.goal_ids.length }) }} ·
              {{ t('settings.workspaces.includedClassrooms', { count: ws.classroom_ids.length }) }}
            </p>
          </div>
          <div class="flex flex-wrap items-center gap-1.5">
            <AppButton
              v-if="activeWorkspaceId !== ws.id"
              variant="outline"
              size="xs"
              :data-testid="`workspace-switch-${ws.id}`"
              @click="switchWorkspace(ws.id)"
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
              <AppInput v-model="editName" />
            </div>
            <div>
              <label class="block text-xs font-medium text-foreground mb-1">{{ t('settings.workspaces.descLabel') }}</label>
              <AppInput v-model="editDesc" />
            </div>
          </div>

          <div class="grid gap-4 md:grid-cols-3">
            <!-- Courses -->
            <div class="space-y-1.5">
              <span class="block text-xs font-semibold text-muted-foreground">
                {{ t('settings.workspaces.includedCourses', { count: editCourseIds.length }) }}
              </span>
              <p v-if="courses.length === 0" class="text-xs text-muted-foreground">{{ t('settings.workspaces.noItemsAvailable') }}</p>
              <label
                v-for="c in courses"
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
            <div class="space-y-1.5">
              <span class="block text-xs font-semibold text-muted-foreground">
                {{ t('settings.workspaces.includedGoals', { count: editGoalIds.length }) }}
              </span>
              <p v-if="goals.length === 0" class="text-xs text-muted-foreground">{{ t('settings.workspaces.noItemsAvailable') }}</p>
              <label
                v-for="g in goals"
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
            <div class="space-y-1.5">
              <span class="block text-xs font-semibold text-muted-foreground">
                {{ t('settings.workspaces.includedClassrooms', { count: editClassroomIds.length }) }}
              </span>
              <p v-if="classrooms.length === 0" class="text-xs text-muted-foreground">{{ t('settings.workspaces.noItemsAvailable') }}</p>
              <label
                v-for="cl in classrooms"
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
            <AppButton size="xs" :loading="savingEdit" @click="saveEdit">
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
            v-for="c in COLORS"
            :key="c"
            type="button"
            class="h-5 w-5 rounded-full border-2 transition-transform"
            :class="newColor === c ? 'border-foreground scale-110' : 'border-transparent'"
            :style="{ backgroundColor: COLOR_SWATCH[c] }"
            :aria-label="t(`settings.appearance.accents.${c}`)"
            @click="newColor = c"
          />
        </div>
        <AppButton
          size="sm"
          :disabled="!newName.trim() || creating"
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

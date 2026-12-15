<script setup lang="ts">
import { computed, ref, onMounted, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { useClassroom } from '@/composables/useClassroom'
import { useSettings } from '@/composables/useSettings'
import { ALL_LEARNING_WORKSPACE_ID, useWorkspaces } from '@/composables/useWorkspaces'
import { AppBadge, AppButton, AppModal, MotionList } from '@/components/ui'
import WorkspaceSwitcherBar from '@/components/workspaces/WorkspaceSwitcherBar.vue'
import {
  ROLE_PREFERENCE_KEYS,
  normalizeClassroomOverrides,
  useRolePreference,
} from '@/utils/rolePreferences'

const { t } = useI18n()
const router = useRouter()
const { classrooms, loading, lastError, loadClassrooms, createClassroom } = useClassroom()
const {
  activeWorkspaceId,
  activeWorkspace,
  switchWorkspace,
  includesClassroom,
} = useWorkspaces()
const overridesPref = useRolePreference(
  ROLE_PREFERENCE_KEYS.CLASSROOMS_OVERRIDES,
  normalizeClassroomOverrides,
)

const isPinned = (id: string) => Boolean(overridesPref.value.value[id]?.pinned)
const workspaceActionError = ref<string | null>(null)

const visibleClassrooms = computed(() =>
  classrooms.value.filter((c) => includesClassroom(c.id)),
)

const orderedClassrooms = computed(() =>
  visibleClassrooms.value
    .slice()
    .sort((a, b) => Number(isPinned(b.id)) - Number(isPinned(a.id))),
)

watch(activeWorkspaceId, () => {
  workspaceActionError.value = null
})

async function showAllLearning() {
  workspaceActionError.value = null
  try {
    await switchWorkspace(ALL_LEARNING_WORKSPACE_ID)
  } catch {
    workspaceActionError.value = t('settings.workspaces.actionError')
  }
}

const showCreate = ref(false)
const creating = ref(false)
const form = ref({ name: '', description: '', iconEmoji: '' })

onMounted(() => {
  void useSettings().initialize().catch(() => {})
  void loadClassrooms()
})

async function handleCreate() {
  if (!form.value.name.trim()) return
  creating.value = true
  try {
    const classroom = await createClassroom(
      form.value.name.trim(),
      form.value.description.trim() || undefined,
      form.value.iconEmoji.trim() || undefined,
    )
    if (classroom) {
      showCreate.value = false
      form.value = { name: '', description: '', iconEmoji: '' }
      router.push({ name: 'classroom', params: { id: classroom.id } })
    }
  } finally {
    creating.value = false
  }
}
</script>

<template>
  <div>
    <!-- Header -->
    <div class="border-b border-border px-6 py-4 flex items-center justify-between">
      <div>
        <h1 class="text-xl font-bold text-foreground">{{ $t('classrooms.index.title') }}</h1>
        <p class="text-sm text-muted-foreground mt-0.5">{{ $t('classrooms.index.subtitle') }}</p>
      </div>
      <AppButton variant="primary" size="sm" @click="showCreate = true">
        + {{ $t('classrooms.actions.createClassroom') }}
      </AppButton>
    </div>

    <!-- Workspace Switcher -->
    <div class="px-6 pt-4">
      <WorkspaceSwitcherBar
        class="mb-0"
        test-id-prefix="classrooms"
        :shown="orderedClassrooms.length"
        :total="classrooms.length"
      />
      <p v-if="workspaceActionError" role="alert" class="mt-2 text-xs text-destructive">
        {{ workspaceActionError }}
      </p>
    </div>

    <!-- Loading -->
    <div v-if="loading" class="flex items-center justify-center py-20">
      <div class="text-muted-foreground">{{ $t('classrooms.index.loading') }}</div>
    </div>

    <!-- Empty state -->
    <div
      v-else-if="classrooms.length === 0"
      class="flex flex-col items-center justify-center py-20 text-center px-4"
    >
      <div class="w-16 h-16 rounded-2xl bg-primary/10 flex items-center justify-center text-3xl mb-4">
        🏫
      </div>
      <h2 class="text-lg font-semibold text-foreground mb-2">{{ $t('classrooms.index.emptyTitle') }}</h2>
      <p class="text-muted-foreground text-sm max-w-sm mb-6">
        {{ $t('classrooms.index.emptyBody') }}
      </p>
      <AppButton variant="primary" @click="showCreate = true">
        {{ $t('classrooms.index.createFirst') }}
      </AppButton>
    </div>

    <!-- Workspace-filtered empty state -->
    <div
      v-else-if="orderedClassrooms.length === 0 && activeWorkspace"
      data-testid="classrooms-workspace-empty"
      class="flex flex-col items-center justify-center py-20 text-center px-4"
    >
      <div class="w-16 h-16 rounded-2xl bg-primary/10 flex items-center justify-center text-3xl mb-4">
        🏫
      </div>
      <h2 class="text-lg font-semibold text-foreground mb-2">
        {{ $t('settings.workspaces.filteredEmptyClassroomsTitle', { workspace: activeWorkspace.name }) }}
      </h2>
      <p class="text-muted-foreground text-sm max-w-sm mb-6">
        {{ $t('settings.workspaces.filteredEmptyClassroomsBody') }}
      </p>
      <div class="flex flex-wrap justify-center gap-2">
        <AppButton variant="primary" data-testid="classrooms-workspace-show-all" @click="showAllLearning">
          {{ $t('settings.workspaces.switchAllLearning') }}
        </AppButton>
        <AppButton variant="outline" @click="router.push('/settings/personalization?group=workspaces')">
          {{ $t('settings.workspaces.manageItems') }}
        </AppButton>
      </div>
    </div>

    <!-- Classroom grid -->
    <MotionList
      v-else
      appear
      class="p-6 grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-6"
    >
      <RouterLink
        v-for="classroom in orderedClassrooms"
        :key="classroom.id"
        :to="{ name: 'classroom', params: { id: classroom.id } }"
        data-testid="classroom-card"
        class="card pressable block p-4 hover:border-primary/50 [--press-scale:0.985]"
      >
        <!-- Icon + Name -->
        <div class="flex items-center gap-3 mb-3">
          <div
            class="w-10 h-10 rounded-lg bg-primary/10 flex items-center justify-center text-xl flex-shrink-0"
          >
            {{ classroom.icon_emoji ?? '🏫' }}
          </div>
          <div class="min-w-0 flex-1">
            <div class="flex items-center gap-2">
              <h3 class="font-semibold text-foreground truncate">{{ classroom.name }}</h3>
              <AppBadge v-if="isPinned(classroom.id)" variant="primary" data-testid="classroom-pinned-badge">
                {{ $t('classrooms.index.pinnedBadge') }}
              </AppBadge>
            </div>
            <div class="flex items-center gap-2 text-xs text-muted-foreground mt-0.5">
              <span>{{ $t('classrooms.members.count', { count: classroom.member_count ?? 0 }, classroom.member_count ?? 0) }}</span>
              <span class="opacity-40">·</span>
              <span class="capitalize">{{ classroom.my_role }}</span>
            </div>
          </div>
        </div>

        <!-- Description -->
        <p v-if="classroom.description" class="text-sm text-muted-foreground line-clamp-2">
          {{ classroom.description }}
        </p>
      </RouterLink>
    </MotionList>

    <!-- Error -->
    <div v-if="lastError" class="mx-6 mt-4 p-3 bg-destructive/10 border border-destructive/30 rounded-lg text-sm text-destructive">
      {{ lastError }}
    </div>

    <!-- Create classroom modal -->
    <AppModal :open="showCreate" @close="showCreate = false" :title="$t('classrooms.create.title')">
      <div class="space-y-4">
        <div>
          <label class="block text-sm text-muted-foreground mb-1">{{ $t('classrooms.create.nameLabel') }} *</label>
          <input
            v-model="form.name"
            type="text"
            :placeholder="$t('classrooms.create.namePlaceholder')"
            class="w-full px-3 py-2 bg-muted border border-border rounded-lg text-foreground placeholder-muted-foreground text-sm focus:outline-none focus:border-primary"
          />
        </div>

        <div>
          <label class="block text-sm text-muted-foreground mb-1">{{ $t('classrooms.create.descriptionLabel') }}</label>
          <textarea
            v-model="form.description"
            :placeholder="$t('classrooms.create.descriptionPlaceholder')"
            rows="3"
            class="w-full px-3 py-2 bg-muted border border-border rounded-lg text-foreground placeholder-muted-foreground text-sm focus:outline-none focus:border-primary resize-none"
          />
        </div>

        <div>
          <label class="block text-sm text-muted-foreground mb-1">{{ $t('classrooms.create.iconLabel') }}</label>
          <input
            v-model="form.iconEmoji"
            type="text"
            placeholder="🏫"
            maxlength="4"
            class="w-24 px-3 py-2 bg-muted border border-border rounded-lg text-foreground placeholder-muted-foreground text-sm focus:outline-none focus:border-primary"
          />
        </div>
      </div>

      <template #footer>
        <div class="flex gap-3">
          <AppButton variant="secondary" class="flex-1" @click="showCreate = false">
            {{ $t('common.actions.cancel') }}
          </AppButton>
          <AppButton
            variant="primary"
            class="flex-1"
            :disabled="!form.name.trim() || creating"
            :loading="creating"
            @click="handleCreate"
          >
            {{ $t('classrooms.actions.create') }}
          </AppButton>
        </div>
      </template>
    </AppModal>
  </div>
</template>

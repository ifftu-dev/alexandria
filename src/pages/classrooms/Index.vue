<script setup lang="ts">
import { computed, ref, onMounted, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { useClassroom } from '@/composables/useClassroom'
import { useSettings } from '@/composables/useSettings'
import { ALL_LEARNING_WORKSPACE_ID, useWorkspaces } from '@/composables/useWorkspaces'
import { AppBadge, AppButton, AppModal, MotionList } from '@/components/ui'
import PersonByline from '@/components/ui/PersonByline.vue'
import ClassroomCover from './ClassroomCover.vue'
import WorkspaceContext from '@/components/workspaces/WorkspaceContext.vue'
import {
  ROLE_PREFERENCE_KEYS,
  normalizeClassroomOverrides,
  useRolePreference,
} from '@/utils/rolePreferences'

/** Shown inside the Live hub, which has its own heading. */
defineProps<{ embedded?: boolean }>()
const { t } = useI18n()
const router = useRouter()
const {
  classrooms,
  joins,
  loading,
  lastError,
  loadClassrooms,
  loadJoins,
  joinWithInvite,
  cancelJoin,
  createClassroom,
} = useClassroom()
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
  const route = router.currentRoute.value
  if (route.query.action === 'create' || route.query.action === 'join') {
    if (route.query.action === 'create') showCreate.value = true
    else openJoin()
    void router.replace({ query: { ...route.query, action: undefined }, hash: route.hash })
  }
  void useSettings().initialize().catch(() => {})
  void loadClassrooms()
  void loadJoins()
})

// Joining with an invite someone shared.
const showJoin = ref(false)
const joining = ref(false)
const joinError = ref('')
const joinForm = ref({ invite: '', message: '' })

function openJoin() {
  joinError.value = ''
  showJoin.value = true
}

async function handleJoin() {
  if (!joinForm.value.invite.trim() || joining.value) return
  joining.value = true
  joinError.value = ''
  try {
    await joinWithInvite(joinForm.value.invite, joinForm.value.message)
    showJoin.value = false
    joinForm.value = { invite: '', message: '' }
  } catch {
    joinError.value = t('classrooms.join.invalid')
  } finally {
    joining.value = false
  }
}

async function handleCancelJoin(classroomId: string) {
  try {
    await cancelJoin(classroomId)
  } catch {
    // The request stays listed; the next load shows its real state.
  }
}

const joinDate = (iso: string) => {
  const date = new Date(iso.includes('T') ? iso : `${iso.replace(' ', 'T')}Z`)
  return Number.isNaN(date.getTime()) ? iso : date.toLocaleDateString()
}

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
  <div class="mx-auto max-w-[1480px] xl:py-4">
    <!-- Header -->
    <div class="flex flex-wrap gap-4 items-center justify-between">
      <div v-if="!embedded" class="hidden md:block">
        <h1 class="page-title">{{ $t('classrooms.index.title') }}</h1>
        <p class="text-sm text-muted-foreground mt-1">{{ $t('classrooms.index.subtitle') }}</p>
      </div>
      <div class="flex w-full flex-wrap gap-2 md:w-auto">
        <AppButton variant="outline" class="flex-1 md:flex-none min-h-11" @click="openJoin">
          {{ $t('classrooms.join.open') }}
        </AppButton>
        <AppButton variant="primary" class="flex-1 md:flex-none min-h-11" @click="showCreate = true">
          + {{ $t('classrooms.actions.createClassroom') }}
        </AppButton>
      </div>
    </div>

    <!-- This device's own requests, until the owner answers -->
    <ul v-if="joins.length" class="mt-5 space-y-2" data-testid="classroom-joins">
      <li
        v-for="join in joins"
        :key="join.classroom_id"
        class="card flex flex-wrap items-center justify-between gap-3 p-4"
      >
        <div class="min-w-0 flex-1">
          <p class="truncate text-sm font-medium text-foreground">{{ join.name }}</p>
          <p class="text-xs text-muted-foreground">
            {{ join.status === 'denied'
              ? $t('classrooms.join.denied')
              : $t('classrooms.join.pending', { date: joinDate(join.requested_at) }) }}
          </p>
        </div>
        <AppButton variant="ghost" size="xs" @click="handleCancelJoin(join.classroom_id)">
          {{ join.status === 'denied' ? $t('classrooms.join.dismiss') : $t('classrooms.join.cancel') }}
        </AppButton>
      </li>
    </ul>

    <div class="pt-5">
      <WorkspaceContext
        class="mb-0"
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

    <div v-else-if="lastError && !classrooms.length" role="alert" class="py-10 text-center">
      <p class="mb-3 text-sm text-muted-foreground">{{ $t('common.pageLoadFailed') }}</p>
      <AppButton variant="outline" @click="loadClassrooms">{{ $t('common.actions.retry') }}</AppButton>
    </div>

    <!-- Empty state -->
    <div
      v-else-if="classrooms.length === 0"
      class="flex flex-col items-center justify-center py-20 text-center px-4"
    >
      <ClassroomCover room="learn" class="max-w-sm rounded-2xl mb-6" />
      <h2 class="text-lg font-semibold text-foreground mb-2">{{ $t('classrooms.index.emptyTitle') }}</h2>
      <p class="text-muted-foreground text-sm max-w-sm mb-6">
        {{ $t('classrooms.index.emptyBody') }}
      </p>
      <div class="flex flex-wrap justify-center gap-2">
        <AppButton variant="primary" @click="showCreate = true">
          {{ $t('classrooms.index.createFirst') }}
        </AppButton>
        <AppButton variant="outline" @click="openJoin">
          {{ $t('classrooms.join.open') }}
        </AppButton>
      </div>
    </div>

    <!-- Workspace-filtered empty state -->
    <div
      v-else-if="orderedClassrooms.length === 0 && activeWorkspace"
      data-testid="classrooms-workspace-empty"
      class="flex flex-col items-center justify-center py-20 text-center px-4"
    >
      <ClassroomCover :room="activeWorkspace.name" class="max-w-sm rounded-2xl mb-6" />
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
      class="grid gap-5 grid-cols-[repeat(auto-fit,minmax(min(100%,18rem),1fr))]"
    >
      <RouterLink
        v-for="classroom in orderedClassrooms"
        :key="classroom.id"
        :to="{ name: 'classroom', params: { id: classroom.id } }"
        data-testid="classroom-card"
        class="card pressable flex flex-col overflow-hidden min-w-0 max-w-[30rem] group hover:border-primary/60 hover:shadow-md [--press-scale:0.985]"
      >
        <div class="relative">
          <ClassroomCover :room="classroom.name" />
          <AppBadge v-if="isPinned(classroom.id)" variant="primary" class="absolute top-3 end-3 !bg-card" data-testid="classroom-pinned-badge">
            {{ $t('classrooms.index.pinnedBadge') }}
          </AppBadge>
        </div>
        <div class="p-5 flex flex-col flex-1 gap-2">
          <h3 class="font-semibold text-lg text-foreground leading-snug break-words group-hover:text-primary">
            <span v-if="classroom.icon_emoji">{{ classroom.icon_emoji }} </span>{{ classroom.name }}
          </h3>
          <p v-if="classroom.description" class="text-sm text-muted-foreground line-clamp-2 break-words">{{ classroom.description }}</p>
          <div v-if="classroom.owner || classroom.moderators?.length" class="text-xs text-muted-foreground">
            <PersonByline :lead="classroom.owner" :co="classroom.moderators" role="owner" presence="members" />
          </div>
          <div class="mt-auto pt-3">
            <div class="border-t border-border pt-3 flex flex-wrap gap-2 items-center text-xs text-muted-foreground">
              <svg class="size-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.65" aria-hidden="true">
                <circle cx="9" cy="8" r="3.5"/><path d="M2 20v-1a7 5 0 0 1 14 0v1M15 5a3 3 0 0 1 0 6m2 3q5 1 5 6"/>
              </svg>
              {{ $t('classrooms.members.count', { count: classroom.member_count ?? 0 }, classroom.member_count ?? 0) }}
              <AppBadge v-if="classroom.my_role" variant="primary">{{ $t(classroom.my_role === 'owner' ? 'classrooms.roles.ownerSection' : classroom.my_role === 'moderator' ? 'classrooms.roles.moderator' : 'classrooms.roles.member') }}</AppBadge>
              <span aria-hidden="true" class="ms-auto hidden md:block text-lg text-primary rtl:rotate-180">→</span>
            </div>
          </div>
        </div>
      </RouterLink>
    </MotionList>

    <!-- Error -->
    <div v-if="lastError && classrooms.length" class="mx-6 mt-4 p-3 bg-destructive/10 border border-destructive/30 rounded-lg text-sm text-destructive">
      {{ lastError }}
    </div>

    <!-- Join with an invite -->
    <AppModal :open="showJoin" @close="showJoin = false" :title="$t('classrooms.join.title')">
      <form id="classroom-join-form" class="space-y-4" @submit.prevent="handleJoin">
        <p class="text-sm text-muted-foreground">{{ $t('classrooms.join.hint') }}</p>
        <div>
          <label for="classroom-join-invite" class="block text-sm text-muted-foreground mb-1">{{ $t('classrooms.join.inviteLabel') }}</label>
          <textarea
            id="classroom-join-invite"
            v-model="joinForm.invite"
            rows="3"
            required
            spellcheck="false"
            autocapitalize="off"
            :placeholder="$t('classrooms.join.invitePlaceholder')"
            class="w-full px-3 py-2 bg-muted border border-border rounded-lg text-foreground placeholder-muted-foreground text-base sm:text-sm font-mono focus:outline-none focus:border-primary resize-none break-all"
          />
        </div>
        <div>
          <label for="classroom-join-message" class="block text-sm text-muted-foreground mb-1">{{ $t('classrooms.join.messageLabel') }}</label>
          <input
            id="classroom-join-message"
            v-model="joinForm.message"
            type="text"
            maxlength="500"
            class="w-full min-h-10 px-3 py-2 bg-muted border border-border rounded-lg text-foreground text-base sm:text-sm focus:outline-none focus:border-primary"
          />
        </div>
        <p v-if="joinError" role="alert" class="text-sm text-destructive">{{ joinError }}</p>
      </form>
      <template #footer>
        <div class="flex gap-3">
          <AppButton variant="secondary" class="flex-1" @click="showJoin = false">
            {{ $t('common.actions.cancel') }}
          </AppButton>
          <AppButton
            type="submit"
            form="classroom-join-form"
            variant="primary"
            class="flex-1"
            :disabled="!joinForm.invite.trim() || joining"
            :loading="joining"
          >
            {{ $t('classrooms.join.submit') }}
          </AppButton>
        </div>
      </template>
    </AppModal>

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

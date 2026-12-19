<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { useLocalApi } from '@/composables/useLocalApi'
import { useClassroom } from '@/composables/useClassroom'
import { AppButton, AppSwitch } from '@/components/ui'
import PersonByline from '@/components/ui/PersonByline.vue'
import PersonSearch, { type FoundPerson } from '@/components/ui/PersonSearch.vue'
import PreferenceSourceBadge from '@/components/settings/PreferenceSourceBadge.vue'
import {
  CLASSROOM_CHANNEL_TYPE_VALUES,
  ROLE_PREFERENCE_KEYS,
  normalizeClassroomOverrides,
  useRolePreference,
  type ClassroomChannelType,
  type ClassroomPreferenceOverride,
} from '@/utils/rolePreferences'

const { t } = useI18n()
const route = useRoute()
const router = useRouter()
const classroomId = computed(() => route.params.id as string)

const {
  currentClassroom,
  members,
  removedClassroomId,
  enterClassroom,
  exitClassroom,
  leaveClassroom,
  updateClassroom,
  setMemberRole,
  removeMember,
} = useClassroom()
const { invoke } = useLocalApi()

let view = 0
onMounted(async () => {
  view = await enterClassroom(classroomId.value)
})
onBeforeUnmount(() => exitClassroom(view))
watch(removedClassroomId, (id) => {
  if (id && id === classroomId.value) void router.replace({ name: 'classrooms' })
})

const isOwner = computed(() => currentClassroom.value?.my_role === 'owner')

// The owner's edit form for what every member sees.
const details = ref({ name: '', description: '', iconEmoji: '' })
const detailsSaving = ref(false)
const detailsError = ref('')
const detailsSaved = ref(false)
watch(
  () => currentClassroom.value,
  (room) => {
    details.value = {
      name: room?.name ?? '',
      description: room?.description ?? '',
      iconEmoji: room?.icon_emoji ?? '',
    }
  },
  { immediate: true },
)
const detailsChanged = computed(() => {
  const room = currentClassroom.value
  if (!room) return false
  return (
    details.value.name.trim() !== room.name
    || details.value.description.trim() !== (room.description ?? '')
    || details.value.iconEmoji.trim() !== (room.icon_emoji ?? '')
  )
})

async function saveDetails() {
  if (!details.value.name.trim() || detailsSaving.value) return
  detailsSaving.value = true
  detailsError.value = ''
  detailsSaved.value = false
  try {
    await updateClassroom(classroomId.value, {
      name: details.value.name.trim(),
      description: details.value.description.trim() || null,
      iconEmoji: details.value.iconEmoji.trim() || null,
    })
    detailsSaved.value = true
  } catch {
    detailsError.value = t('classrooms.settings.details.saveFailed')
  } finally {
    detailsSaving.value = false
  }
}

const inviteCopied = ref(false)
async function copyInvite() {
  const invite = currentClassroom.value?.invite
  if (!invite) return
  try {
    await navigator.clipboard.writeText(invite)
    inviteCopied.value = true
    setTimeout(() => { inviteCopied.value = false }, 2000)
  } catch {
    inviteCopied.value = false
  }
}

// Picking someone copies a ready-to-send message with the classroom invite.
const inviteCopiedFor = ref<string | null>(null)
async function copyInviteFor(person: FoundPerson | null) {
  const room = currentClassroom.value
  if (!room?.invite) return
  try {
    await navigator.clipboard.writeText(t('classrooms.settings.invite.message', {
      name: room.name,
      join: t('classrooms.join.open'),
      invite: room.invite,
    }))
    inviteCopiedFor.value = person
      ? person.name ?? (person.username ? `@${person.username}` : t('common.people.privateProfile'))
      : ''
  } catch {
    inviteCopiedFor.value = null
  }
}

const defaultChannelPref = useRolePreference(ROLE_PREFERENCE_KEYS.CLASSROOMS_DEFAULT_CHANNEL_TYPE)
const memberPanelPref = useRolePreference(ROLE_PREFERENCE_KEYS.CLASSROOMS_MEMBER_PANEL_DEFAULT)
const overridesPref = useRolePreference(
  ROLE_PREFERENCE_KEYS.CLASSROOMS_OVERRIDES,
  normalizeClassroomOverrides,
)

const prefBusy = ref<string | null>(null)
const prefError = ref('')

const roomOverride = computed<ClassroomPreferenceOverride>(
  () => overridesPref.value.value[classroomId.value] ?? {},
)
const hasRoomOverrides = computed(() => Object.keys(roomOverride.value).length > 0)

const effectivePinned = computed(() => roomOverride.value.pinned ?? false)
const pinnedIsOverride = computed(() => roomOverride.value.pinned !== undefined)

const effectiveCompact = computed(() => roomOverride.value.compact_messages ?? false)
const compactIsOverride = computed(() => roomOverride.value.compact_messages !== undefined)

const effectiveChannelType = computed<ClassroomChannelType>(
  () => roomOverride.value.default_channel_type ?? defaultChannelPref.value.value,
)
const channelTypeIsOverride = computed(() => roomOverride.value.default_channel_type !== undefined)

const canManageChannels = computed(
  () => currentClassroom.value?.my_role === 'owner' || currentClassroom.value?.my_role === 'moderator',
)

async function updateRoomOverride(
  busyKey: string,
  patch: Partial<Record<keyof ClassroomPreferenceOverride, boolean | ClassroomChannelType | undefined>>,
) {
  prefBusy.value = busyKey
  prefError.value = ''
  const targetRoomId = classroomId.value
  try {
    await overridesPref.update((current) => {
      const all = { ...current }
      const next: ClassroomPreferenceOverride = { ...(current[targetRoomId] ?? {}) }
      for (const [k, v] of Object.entries(patch)) {
        if (v === undefined) {
          delete next[k as keyof ClassroomPreferenceOverride]
        } else {
          ;(next as Record<string, unknown>)[k] = v
        }
      }
      if (Object.keys(next).length === 0) {
        delete all[targetRoomId]
      } else {
        all[targetRoomId] = next
      }
      return Object.keys(all).length === 0 ? null : all
    })
  } catch (e) {
    prefError.value = String(e)
  } finally {
    if (prefBusy.value === busyKey) prefBusy.value = null
  }
}

async function resetRoomOverrides() {
  prefBusy.value = 'room-all'
  prefError.value = ''
  const targetRoomId = classroomId.value
  try {
    await overridesPref.update((current) => {
      const all = { ...current }
      delete all[targetRoomId]
      return Object.keys(all).length === 0 ? null : all
    })
  } catch (e) {
    prefError.value = String(e)
  } finally {
    if (prefBusy.value === 'room-all') prefBusy.value = null
  }
}

async function runProfileDefault(busyKey: string, action: () => Promise<void>) {
  prefBusy.value = busyKey
  prefError.value = ''
  try {
    await action()
  } catch (e) {
    prefError.value = String(e)
  } finally {
    prefBusy.value = null
  }
}

const roleLabel = (role: string) =>
  role === 'owner'
    ? t('classrooms.roles.ownerSection')
    : role === 'moderator'
      ? t('classrooms.roles.moderator')
      : t('classrooms.roles.member')

async function handleSetRole(stakeAddress: string, role: string) {
  if (role !== 'member' && role !== 'moderator') return
  try {
    await setMemberRole(classroomId.value, stakeAddress, role)
  } catch (e) {
    console.error(e)
  }
}

async function handleKick(stakeAddress: string) {
  if (!confirm(t('classrooms.settings.confirmKick'))) return
  try {
    await removeMember(classroomId.value, stakeAddress)
  } catch (e) {
    console.error(e)
  }
}

async function handleArchive() {
  if (!confirm(t('classrooms.settings.confirmArchive'))) return
  try {
    await invoke('classroom_archive', { classroomId: classroomId.value })
    router.push({ name: 'classrooms' })
  } catch (e) {
    console.error(e)
  }
}

async function handleLeave() {
  if (!confirm(t('classrooms.settings.confirmLeave'))) return
  try {
    await leaveClassroom(classroomId.value)
    router.push({ name: 'classrooms' })
  } catch (e) {
    console.error(e)
  }
}
</script>

<template>
  <div>
    <!-- Header -->
    <div class="border-b border-border px-6 py-4 flex items-center gap-3">
      <RouterLink
        :to="{ name: 'classroom', params: { id: classroomId } }"
        class="text-muted-foreground hover:text-foreground transition-colors"
      >
        ← {{ $t('common.actions.back') }}
      </RouterLink>
      <div>
        <h1 class="text-xl font-bold text-foreground">{{ $t('classrooms.settings.title') }}</h1>
        <p class="text-sm text-muted-foreground">{{ currentClassroom?.name }}</p>
      </div>
    </div>

    <div class="max-w-2xl mx-auto px-4 sm:px-6 py-8 space-y-6">
      <!-- Invite: pick someone to copy the invite for them, or copy it directly -->
      <section class="card p-5 sm:p-6 space-y-4" data-testid="classroom-invite-card">
        <div>
          <h2 class="text-base font-semibold text-foreground">{{ $t('classrooms.settings.invite.title') }}</h2>
          <p class="mt-0.5 text-xs text-muted-foreground">{{ $t('classrooms.settings.invite.subtitle') }}</p>
        </div>
        <PersonSearch
          v-if="currentClassroom?.invite"
          :label="$t('classrooms.settings.invite.find')"
          :action="$t('classrooms.settings.invite.action')"
          :link-label="$t('classrooms.settings.invite.copyLink')"
          @pick="copyInviteFor"
          @copy-link="copyInviteFor(null)"
        />
        <p v-if="inviteCopiedFor !== null" class="text-xs text-muted-foreground" role="status">
          {{ inviteCopiedFor ? $t('classrooms.settings.invite.copiedFor', { name: inviteCopiedFor }) : $t('classrooms.settings.invite.copied') }}
        </p>
        <div class="border-t border-border pt-3">
          <label for="classroom-invite" class="block text-sm text-muted-foreground mb-1">{{ $t('classrooms.settings.inviteCode') }}</label>
          <div class="flex gap-2 min-w-0">
            <input
              id="classroom-invite"
              data-testid="classroom-invite"
              readonly
              :value="currentClassroom?.invite ?? '—'"
              class="min-w-0 flex-1 px-3 py-2 bg-muted border border-border rounded-lg text-foreground text-sm font-mono truncate"
              @focus="($event.target as HTMLInputElement).select()"
            />
            <AppButton variant="secondary" size="sm" :disabled="!currentClassroom?.invite" @click="copyInvite">
              {{ inviteCopied ? $t('classrooms.settings.inviteCopied') : $t('common.actions.copy') }}
            </AppButton>
          </div>
          <p class="text-xs text-muted-foreground mt-1">{{ $t('classrooms.settings.inviteHint') }}</p>
        </div>
      </section>

      <!-- Personal preferences for this classroom (never alters shared classroom permissions) -->
      <section class="card p-6 space-y-4" data-testid="classroom-personal-preferences">
        <div class="flex flex-wrap items-start justify-between gap-3">
          <div class="space-y-1">
            <div class="flex flex-wrap items-center gap-2">
              <h2 class="text-base font-semibold text-foreground">{{ $t('classrooms.settings.personalPreferences.title') }}</h2>
              <PreferenceSourceBadge
                provenance="personal_preference"
                :label="$t('classrooms.settings.personalPreferences.scopeBadge')"
              />
            </div>
            <p class="text-xs text-muted-foreground">
              {{ $t('classrooms.settings.personalPreferences.subtitle') }}
            </p>
          </div>
          <AppButton
            v-if="hasRoomOverrides"
            variant="ghost"
            size="xs"
            :loading="prefBusy === 'room-all'"
            :disabled="!overridesPref.available.value"
            data-testid="classroom-reset-overrides"
            @click="resetRoomOverrides"
          >
            {{ $t('classrooms.settings.personalPreferences.resetAllRoom') }}
          </AppButton>
        </div>

        <p
          v-if="overridesPref.loading.value || memberPanelPref.loading.value"
          role="status"
          class="text-xs text-muted-foreground"
          data-testid="classroom-prefs-loading"
        >
          {{ $t('common.actions.loading') }}
        </p>

        <div class="space-y-3">
          <!-- Pin classroom -->
          <div class="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-border p-3">
            <div class="min-w-0 flex-1 space-y-1">
              <div class="flex flex-wrap items-center gap-2">
                <span class="text-sm font-medium text-foreground">{{ $t('classrooms.settings.personalPreferences.pinLabel') }}</span>
                <PreferenceSourceBadge
                  :provenance="pinnedIsOverride ? 'custom_override' : 'inherited_default'"
                  :label="$t(`classrooms.settings.personalPreferences.provenance.${pinnedIsOverride ? 'custom_override' : 'inherited_default'}`)"
                  :show-reset="pinnedIsOverride"
                  :reset-label="$t('classrooms.settings.personalPreferences.removeOverride')"
                  :resetting="prefBusy === 'pinned'"
                  :reset-disabled="!overridesPref.available.value"
                  @reset="updateRoomOverride('pinned', { pinned: undefined })"
                />
              </div>
              <p class="text-xs text-muted-foreground">{{ $t('classrooms.settings.personalPreferences.pinHint') }}</p>
            </div>
            <AppSwitch
              :model-value="effectivePinned"
              :disabled="!overridesPref.available.value"
              :label="$t('classrooms.settings.personalPreferences.pinLabel')"
              data-testid="classroom-pref-pin"
              @update:model-value="(next: boolean) => updateRoomOverride('pinned', { pinned: next })"
            />
          </div>

          <!-- Compact messages -->
          <div class="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-border p-3">
            <div class="min-w-0 flex-1 space-y-1">
              <div class="flex flex-wrap items-center gap-2">
                <span class="text-sm font-medium text-foreground">{{ $t('classrooms.settings.personalPreferences.compactLabel') }}</span>
                <PreferenceSourceBadge
                  :provenance="compactIsOverride ? 'custom_override' : 'inherited_default'"
                  :label="$t(`classrooms.settings.personalPreferences.provenance.${compactIsOverride ? 'custom_override' : 'inherited_default'}`)"
                  :show-reset="compactIsOverride"
                  :reset-label="$t('classrooms.settings.personalPreferences.removeOverride')"
                  :resetting="prefBusy === 'compact'"
                  :reset-disabled="!overridesPref.available.value"
                  @reset="updateRoomOverride('compact', { compact_messages: undefined })"
                />
              </div>
              <p class="text-xs text-muted-foreground">{{ $t('classrooms.settings.personalPreferences.compactHint') }}</p>
            </div>
            <AppSwitch
              :model-value="effectiveCompact"
              :disabled="!overridesPref.available.value"
              :label="$t('classrooms.settings.personalPreferences.compactLabel')"
              data-testid="classroom-pref-compact"
              @update:model-value="(next: boolean) => updateRoomOverride('compact', { compact_messages: next })"
            />
          </div>

          <!-- Per-classroom default channel type (for owners/moderators) -->
          <div v-if="canManageChannels" class="space-y-2 rounded-lg border border-border p-3">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <label for="classroom-channel-type-pref" class="text-sm font-medium text-foreground">
                {{ $t('classrooms.settings.personalPreferences.channelTypeLabel') }}
              </label>
              <PreferenceSourceBadge
                :provenance="channelTypeIsOverride ? 'custom_override' : 'inherited_default'"
                :label="$t(`classrooms.settings.personalPreferences.provenance.${channelTypeIsOverride ? 'custom_override' : 'inherited_default'}`)"
                :show-reset="channelTypeIsOverride"
                :reset-label="$t('classrooms.settings.personalPreferences.removeOverride')"
                :resetting="prefBusy === 'channel-type'"
                :reset-disabled="!overridesPref.available.value"
                @reset="updateRoomOverride('channel-type', { default_channel_type: undefined })"
              />
            </div>
            <p class="text-xs text-muted-foreground">
              {{ $t('classrooms.settings.personalPreferences.channelTypeHint') }}
            </p>
            <select
              id="classroom-channel-type-pref"
              :value="effectiveChannelType"
              :disabled="!overridesPref.available.value"
              data-testid="classroom-pref-channel-type"
              class="w-full sm:w-64 min-h-10 rounded-lg border border-border bg-muted px-3 py-2 text-sm text-foreground focus:border-primary focus:outline-none disabled:opacity-60"
              @change="updateRoomOverride('channel-type', { default_channel_type: ($event.target as HTMLSelectElement).value as ClassroomChannelType })"
            >
              <option v-for="option in CLASSROOM_CHANNEL_TYPE_VALUES" :key="option" :value="option">
                {{ option === 'announcement' ? $t('classrooms.channels.typeAnnouncement') : $t('classrooms.channels.typeText') }}
              </option>
            </select>
          </div>

          <!-- Device-level member panel default -->
          <div class="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-border p-3">
            <div class="min-w-0 flex-1 space-y-1">
              <div class="flex flex-wrap items-center gap-2">
                <span class="text-sm font-medium text-foreground">{{ $t('classrooms.settings.personalPreferences.memberPanelLabel') }}</span>
                <PreferenceSourceBadge
                  :provenance="memberPanelPref.provenance.value"
                  :label="$t(`classrooms.settings.personalPreferences.provenance.${memberPanelPref.provenance.value}`)"
                  :show-reset="memberPanelPref.isOverride.value"
                  :reset-label="$t('classrooms.settings.personalPreferences.resetDefault')"
                  :resetting="prefBusy === 'member-panel'"
                  :reset-disabled="!memberPanelPref.available.value"
                  @reset="runProfileDefault('member-panel', () => memberPanelPref.reset())"
                />
              </div>
              <p class="text-xs text-muted-foreground">{{ $t('classrooms.settings.personalPreferences.memberPanelHint') }}</p>
            </div>
            <AppSwitch
              :model-value="memberPanelPref.value.value"
              :disabled="!memberPanelPref.available.value || memberPanelPref.saving.value"
              :label="$t('classrooms.settings.personalPreferences.memberPanelLabel')"
              data-testid="classroom-pref-member-panel"
              @update:model-value="(next: boolean) => runProfileDefault('member-panel', () => memberPanelPref.set(next))"
            />
          </div>
        </div>

        <p v-if="prefError" role="alert" class="text-xs text-destructive">{{ prefError }}</p>
      </section>

      <!-- What every member sees: the owner edits it -->
      <section v-if="isOwner" class="card p-6" data-testid="classroom-details">
        <h2 class="text-base font-semibold text-foreground mb-1">{{ $t('classrooms.settings.details.title') }}</h2>
        <p class="text-xs text-muted-foreground mb-4">{{ $t('classrooms.settings.details.hint') }}</p>
        <form class="space-y-4" @submit.prevent="saveDetails">
          <div>
            <label for="classroom-name" class="block text-sm text-muted-foreground mb-1">{{ $t('classrooms.create.nameLabel') }}</label>
            <input
              id="classroom-name"
              v-model="details.name"
              type="text"
              maxlength="100"
              required
              class="w-full min-h-10 px-3 py-2 bg-muted border border-border rounded-lg text-foreground text-base sm:text-sm focus:outline-none focus:border-primary"
            />
          </div>
          <div>
            <label for="classroom-description" class="block text-sm text-muted-foreground mb-1">{{ $t('classrooms.create.descriptionLabel') }}</label>
            <textarea
              id="classroom-description"
              v-model="details.description"
              rows="3"
              maxlength="1000"
              class="w-full px-3 py-2 bg-muted border border-border rounded-lg text-foreground text-base sm:text-sm focus:outline-none focus:border-primary resize-none"
            />
          </div>
          <div>
            <label for="classroom-icon" class="block text-sm text-muted-foreground mb-1">{{ $t('classrooms.create.iconLabel') }}</label>
            <input
              id="classroom-icon"
              v-model="details.iconEmoji"
              type="text"
              maxlength="4"
              class="w-24 min-h-10 px-3 py-2 bg-muted border border-border rounded-lg text-foreground text-base sm:text-sm focus:outline-none focus:border-primary"
            />
          </div>
          <div class="flex flex-wrap items-center gap-3">
            <AppButton
              type="submit"
              variant="primary"
              size="sm"
              :disabled="!details.name.trim() || !detailsChanged || detailsSaving"
              :loading="detailsSaving"
            >
              {{ $t('common.actions.save') }}
            </AppButton>
            <p v-if="detailsSaved && !detailsChanged" role="status" class="text-xs text-muted-foreground">{{ $t('classrooms.settings.details.saved') }}</p>
            <p v-if="detailsError" role="alert" class="text-xs text-destructive">{{ detailsError }}</p>
          </div>
        </form>
      </section>

      <!-- Members -->
      <section class="card p-6" data-testid="classroom-settings-members">
        <h2 class="text-base font-semibold text-foreground mb-4">
          {{ $t('classrooms.settings.membersHeading') }} ({{ members.length }})
        </h2>
        <div class="space-y-2">
          <div
            v-for="m in members"
            :key="m.stake_address"
            class="flex flex-wrap items-center justify-between gap-2 py-2"
          >
            <div class="min-w-0 flex-1 basis-44">
              <div class="flex min-w-0">
                <PersonByline
                  :lead="{ display_name: m.display_name, username: m.username ?? null }"
                  :role="m.role === 'owner' ? 'owner' : 'member'"
                />
              </div>
              <div class="ms-[1.875rem] text-xs text-muted-foreground">{{ roleLabel(m.role) }}</div>
            </div>

            <!-- Role + kick actions (owner only, not for self) -->
            <div
              v-if="currentClassroom?.my_role === 'owner' && m.role !== 'owner'"
              class="flex items-center gap-2 flex-shrink-0"
            >
              <select
                :value="m.role"
                :aria-label="$t('classrooms.settings.roleLabel')"
                @change="handleSetRole(m.stake_address, ($event.target as HTMLSelectElement).value)"
                class="min-h-9 text-xs bg-muted border border-border rounded px-2 py-1 text-foreground"
              >
                <option value="member">{{ $t('classrooms.roles.member') }}</option>
                <option value="moderator">{{ $t('classrooms.roles.moderator') }}</option>
              </select>
              <AppButton variant="ghost" size="xs" @click="handleKick(m.stake_address)" class="text-destructive hover:text-destructive">
                {{ $t('classrooms.settings.kick') }}
              </AppButton>
            </div>
          </div>
        </div>
      </section>

      <!-- Danger zone -->
      <section v-if="isOwner" class="card p-6 border-destructive/30">
        <h2 class="text-base font-semibold text-destructive mb-4">{{ $t('classrooms.settings.dangerZone') }}</h2>
        <div class="flex items-center justify-between gap-4">
          <div class="min-w-0">
            <p class="text-sm text-foreground">{{ $t('classrooms.settings.archiveTitle') }}</p>
            <p class="text-xs text-muted-foreground">{{ $t('classrooms.settings.archiveBody') }}</p>
          </div>
          <AppButton variant="danger" size="sm" @click="handleArchive">
            {{ $t('classrooms.settings.archive') }}
          </AppButton>
        </div>
      </section>

      <!-- Leave classroom -->
      <section
        v-if="currentClassroom?.my_role !== 'owner'"
        class="card p-6"
      >
        <div class="flex items-center justify-between gap-4">
          <div class="min-w-0">
            <p class="text-sm text-foreground">{{ $t('classrooms.settings.leaveTitle') }}</p>
            <p class="text-xs text-muted-foreground">{{ $t('classrooms.settings.leaveBody') }}</p>
          </div>
          <AppButton variant="secondary" size="sm" @click="handleLeave">
            {{ $t('classrooms.settings.leave') }}
          </AppButton>
        </div>
      </section>
    </div>
  </div>
</template>

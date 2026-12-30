<script setup lang="ts">
/**
 * Settings → Plugins.
 *
 * Single-stop management surface for community plugins. Lists installed
 * plugins with enable/disable toggle, install-from-disk picker, docs
 * viewer, donate button, capability grants, uninstall, and an inbox
 * tab for instructors reviewing IRL Review submissions.
 */

import { ref, computed, onMounted, onBeforeUnmount, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { useLocalApi } from '@/composables/useLocalApi'
import { useDisplayNames } from '@/composables/useDisplayNames'
import { useLearnerName } from '@/composables/useLearnerName'
import { onProfileLocked, useProfiles } from '@/composables/useProfiles'
import {
  emitReviewFeedbackReceived,
  emitSubmissionWaitingReview,
} from '@/composables/useAutomationEvents'
import { usePluginSafeMode } from '@/composables/usePluginSafeMode'
import { isCommunityPlugin, summarizePluginPermissions } from '@/domain/pluginSafeMode'
import {
  AppButton,
  AppInput,
  AppTextarea,
  AppBadge,
  AppSpinner,
  AppAlert,
  AppModal,
  AppSwitch,
  AppTabs,
  ConfirmDialog,
  EmptyState,
} from '@/components/ui'
import type {
  InstalledPlugin,
  IrlSubmission,
  ReviewQueueItem,
  PluginCapability,
  PluginManifest,
  PluginPermissionRecord,
  SkillDetail,
} from '@/types'

const { t } = useI18n()
const { invoke } = useLocalApi()
const router = useRouter()
const { ensureNames } = useDisplayNames()
const learnerName = useLearnerName()
// Skill names for review ratings, keyed by skill id; an id is never shown.
const skillNames = ref<Record<string, string>>({})
async function ensureSkillNames(ids: string[]) {
  const want = [...new Set(ids)].filter(id => !(id in skillNames.value))
  const found = await Promise.all(want.map(id => invoke<SkillDetail | null>('get_skill', { skillId: id })
    .then(detail => [id, detail?.skill.name ?? ''] as const, () => [id, ''] as const)))
  skillNames.value = { ...skillNames.value, ...Object.fromEntries(found) }
}
const skillName = (id: string) => skillNames.value[id] || t('instructor.workspace.unknownSkill')
const profiles = useProfiles()
const {
  safeMode,
  allowPersistentGrants,
  setSafeMode,
  setAllowPersistentGrants,
  revokeAllPermissions,
} = usePluginSafeMode()

let panelGeneration = 0
let unlistenProfileLocked: (() => void) | null = null

function resetPanelForProfileChange() {
  panelGeneration += 1
  plugins.value = []
  manifests.value = {}
  permissions.value = {}
  thumbnails.value = {}
  safetyStatus.value = null
  safetyError.value = null
  installError.value = null
  installSuccess.value = null
  confirmingRevokeAll.value = false
  revokingAll.value = false
}

watch(
  [profiles.activeProfileId, profiles.isLockBlocked],
  ([nextId, locked], [prevId]) => {
    if (locked || nextId !== prevId) {
      resetPanelForProfileChange()
    }
  },
  { flush: 'sync' },
)

function openDocs(p: InstalledPlugin) {
  void router.push(`/settings/plugins/${p.plugin_cid}/docs`)
}

// The card body opens the plugin's own settings page; the guide stays one
// click away from there and from the card's Guide action.
function openSettings(p: InstalledPlugin) {
  void router.push(`/settings/plugins/${p.plugin_cid}`)
}

// ---- Tab state ------------------------------------------------------------
const activeTab = ref<'installed' | 'inbox' | 'my-submissions'>('installed')
const tabs = computed(() => [
  { key: 'installed', label: t('settings.plugins.tabs.installed'), count: plugins.value.length },
  { key: 'inbox', label: t('settings.plugins.tabs.inbox'), count: pendingInbox.value.length },
  { key: 'my-submissions', label: t('settings.plugins.tabs.mySubmissions'), count: mySubmissions.value.length },
])

// ---- Installed plugins ----------------------------------------------------
const plugins = ref<InstalledPlugin[]>([])
const manifests = ref<Record<string, PluginManifest>>({})
const permissions = ref<Record<string, PluginPermissionRecord[]>>({})
const loading = ref(true)
const installPath = ref('')
const installing = ref(false)
const installError = ref<string | null>(null)
const installSuccess = ref<string | null>(null)

// Thumbnail data URLs keyed by plugin_cid (resolved from manifest.icon_path).
const thumbnails = ref<Record<string, string>>({})

// ---- Plugin search ----
const pluginQuery = ref('')
const filteredPlugins = computed(() => {
  const q = pluginQuery.value.trim().toLowerCase()
  if (!q) return plugins.value
  const terms = q.split(/\s+/)
  return plugins.value.filter((p) => {
    const m = manifests.value[p.plugin_cid]
    const hay = [
      p.name,
      p.version,
      p.source,
      m?.description ?? '',
      ...(m?.capabilities ?? []),
      ...(m?.subject_tags ?? []),
    ]
      .join(' ')
      .toLowerCase()
    return terms.every((t) => hay.includes(t))
  })
})

// Deterministic gradient + monogram fallback when a plugin ships no icon.
function thumbGradient(cid: string): string {
  let h = 0
  for (let i = 0; i < cid.length; i++) h = (h * 31 + cid.charCodeAt(i)) >>> 0
  const a = h % 360
  const b = (a + 60) % 360
  return `linear-gradient(135deg, hsl(${a} 70% 55%), hsl(${b} 70% 45%))`
}
function monogram(name: string): string {
  return (name.trim()[0] || '?').toUpperCase()
}

// Resolve a dependency plugin id (`did:peer:4…#slug`) to a friendly name: the
// installed plugin carrying that manifest id, else the slug.
function nameForPluginId(id: string): string {
  for (const p of plugins.value) {
    if (manifests.value[p.plugin_cid]?.id === id) return p.name
  }
  const hash = id.indexOf('#')
  return hash >= 0 ? id.slice(hash + 1) : id
}

// Plugins this one depends on (declared in its manifest), as names.
function dependencyNames(cid: string): string[] {
  return (manifests.value[cid]?.dependencies ?? []).map(nameForPluginId)
}

// Installed plugins that depend on this one (reverse edge), as names. These
// block uninstalling this plugin until they are removed first.
function requiredByNames(cid: string): string[] {
  const myId = manifests.value[cid]?.id
  if (!myId) return []
  return plugins.value
    .filter((p) => (manifests.value[p.plugin_cid]?.dependencies ?? []).includes(myId))
    .map((p) => p.name)
}

// Uninstall confirm
const uninstallTarget = ref<InstalledPlugin | null>(null)
const confirmingRevokeAll = ref(false)
const revokingAll = ref(false)
const safetyStatus = ref<string | null>(null)
const safetyError = ref<string | null>(null)

const permissionSummary = computed(() =>
  summarizePluginPermissions(plugins.value, permissions.value),
)

async function toggleSafeMode(next: boolean) {
  const gen = panelGeneration
  safetyError.value = null
  safetyStatus.value = null
  try {
    await setSafeMode(next)
    if (gen !== panelGeneration) return
    safetyStatus.value = t('plugins.safeMode.statusUpdated')
  } catch (e) {
    if (gen !== panelGeneration) return
    safetyError.value = t('settings.plugins.toggleFailed', { msg: String(e) })
  }
}

async function togglePersistentGrants(next: boolean) {
  const gen = panelGeneration
  safetyError.value = null
  safetyStatus.value = null
  try {
    await setAllowPersistentGrants(next)
    if (gen !== panelGeneration) return
    safetyStatus.value = t('plugins.safeMode.statusUpdated')
  } catch (e) {
    if (gen !== panelGeneration) return
    safetyError.value = t('settings.plugins.toggleFailed', { msg: String(e) })
  }
}

async function doRevokeAllPermissions() {
  const gen = panelGeneration
  confirmingRevokeAll.value = false
  revokingAll.value = true
  safetyError.value = null
  safetyStatus.value = null
  try {
    const count = await revokeAllPermissions(plugins.value, permissions.value)
    if (gen !== panelGeneration) return
    await refresh()
    if (gen !== panelGeneration) return
    safetyStatus.value = t('plugins.safeMode.revokedAllSuccess', { count })
  } catch (e) {
    if (gen !== panelGeneration) return
    safetyError.value = t('settings.plugins.revokeFailed', { msg: String(e) })
  } finally {
    if (gen === panelGeneration) revokingAll.value = false
  }
}

onMounted(async () => {
  unlistenProfileLocked = onProfileLocked(resetPanelForProfileChange)
  await Promise.all([refresh(), loadInbox(), loadMySubmissions()])
})

onBeforeUnmount(() => {
  panelGeneration += 1
  unlistenProfileLocked?.()
  unlistenProfileLocked = null
})

async function refresh() {
  const gen = panelGeneration
  loading.value = true
  try {
    const list = await invoke<InstalledPlugin[]>('plugin_list')
    if (gen !== panelGeneration) return
    plugins.value = list
    const detail = await Promise.all(
      list.map(async (p) => {
        const [m, perms] = await Promise.all([
          invoke<PluginManifest>('plugin_get_manifest', { pluginCid: p.plugin_cid }).catch(
            () => null,
          ),
          invoke<PluginPermissionRecord[]>('plugin_list_permissions', {
            pluginId: p.plugin_id,
          }).catch(() => [] as PluginPermissionRecord[]),
        ])
        return { cid: p.plugin_cid, m, perms }
      }),
    )
    if (gen !== panelGeneration) return
    const mMap: Record<string, PluginManifest> = {}
    const pMap: Record<string, PluginPermissionRecord[]> = {}
    for (const d of detail) {
      if (d.m) mMap[d.cid] = d.m
      pMap[d.cid] = d.perms
    }
    manifests.value = mMap
    permissions.value = pMap
    void loadThumbnails()
  } catch (e) {
    if (gen === panelGeneration) {
      installError.value = t('settings.plugins.loadFailed', { msg: String(e) })
    }
  } finally {
    if (gen === panelGeneration) loading.value = false
  }
}

async function loadThumbnails() {
  const next: Record<string, string> = {}
  await Promise.all(
    plugins.value.map(async (p) => {
      const icon = manifests.value[p.plugin_cid]?.icon_path
      if (!icon) return
      try {
        const url = await invoke<string>('plugin_read_asset_data_url', {
          pluginCid: p.plugin_cid,
          path: icon,
        })
        if (url) next[p.plugin_cid] = url
      } catch {
        // fall back to monogram
      }
    }),
  )
  thumbnails.value = next
}

async function install() {
  const path = installPath.value.trim()
  if (!path) {
    installError.value = t('settings.plugins.enterPath')
    return
  }
  installing.value = true
  installError.value = null
  installSuccess.value = null
  try {
    const result = await invoke<InstalledPlugin>('plugin_install_from_file', {
      directory: path,
    })
    installSuccess.value = t('settings.plugins.installed', { name: result.name, version: result.version })
    installPath.value = ''
    await refresh()
  } catch (e) {
    installError.value = t('settings.plugins.installFailed', { msg: String(e) })
  } finally {
    installing.value = false
  }
}

async function toggleEnabled(p: InstalledPlugin) {
  const next = !p.enabled
  try {
    await invoke('plugin_set_enabled', { pluginCid: p.plugin_cid, enabled: next })
    p.enabled = next
  } catch (e) {
    installError.value = t('settings.plugins.toggleFailed', { msg: String(e) })
  }
}

function confirmUninstall(p: InstalledPlugin) {
  uninstallTarget.value = p
}

async function doUninstall() {
  const p = uninstallTarget.value
  if (!p) return
  uninstallTarget.value = null
  try {
    await invoke('plugin_uninstall', { pluginCid: p.plugin_cid })
    await refresh()
  } catch (e) {
    installError.value = t('settings.plugins.uninstallFailed', { msg: String(e) })
  }
}

function donate(p: InstalledPlugin) {
  const url = manifests.value[p.plugin_cid]?.donate_url
  if (!url) return
  window.open(url, '_blank', 'noopener,noreferrer')
}

async function revoke(plugin: InstalledPlugin, capability: PluginCapability) {
  try {
    // Grants belong to the plugin (manifest id), so every installed version
    // of it loses the permission.
    await invoke('plugin_revoke_capability', { pluginId: plugin.plugin_id, capability })
    const perms = await invoke<PluginPermissionRecord[]>('plugin_list_permissions', {
      pluginId: plugin.plugin_id,
    })
    const next = { ...permissions.value }
    for (const p of plugins.value) if (p.plugin_id === plugin.plugin_id) next[p.plugin_cid] = perms
    permissions.value = next
  } catch (e) {
    installError.value = t('settings.plugins.revokeFailed', { msg: String(e) })
  }
}

// ---- IRL Review: instructor inbox ----------------------------------------
const pendingInbox = ref<ReviewQueueItem[]>([])
const reviewing = ref<IrlSubmission | null>(null)
const reviewScore = ref(0.8)
const reviewFeedback = ref('')
const reviewSkillRatings = ref<Record<string, number>>({})
const reviewSubmitting = ref(false)
const reviewError = ref<string | null>(null)

async function loadInbox() {
  try {
    pendingInbox.value = await invoke<ReviewQueueItem[]>('irl_list_pending', { pluginId: null })
    if (pendingInbox.value.length > 0) {
      const ids = pendingInbox.value.map((i) => i.id).sort().join(',')
      void emitSubmissionWaitingReview({
        pendingCount: pendingInbox.value.length,
        topic: pendingInbox.value[0]?.activity_title ?? '',
        dedupeKey: `plugin-inbox:${ids}`,
      }).catch(() => {})
    }
  } catch (e) {
    console.error('failed to load instructor inbox', e)
  }
}

async function openReview(item: ReviewQueueItem) {
  if (item.review_course_id) {
    await router.push({ path: `/instructor/review/${item.id}`, query: { course: item.review_course_id } })
    return
  }
  reviewError.value = null
  let s: IrlSubmission | null
  try {
    s = await invoke<IrlSubmission | null>('irl_get_submission', {
      submissionId: item.id,
      claimIfUnassigned: true,
    })
  } catch (error) {
    reviewError.value = String(error)
    return
  }
  if (!s) {
    await loadInbox()
    return
  }
  reviewing.value = s
  void learnerName.ensure(s.learner_did)
  reviewScore.value = 0.8
  reviewFeedback.value = ''
  reviewError.value = null
  const skills = parseSkills(s.skills_json)
  const map: Record<string, number> = {}
  for (const sk of skills) map[sk] = 0.8
  reviewSkillRatings.value = map
  void ensureSkillNames(skills)
}

async function submitReview() {
  if (!reviewing.value) return
  reviewSubmitting.value = true
  reviewError.value = null
  try {
    await invoke('irl_post_review', {
      submissionId: reviewing.value.id,
      score: reviewScore.value,
      feedback: reviewFeedback.value,
      skillRatingsJson: JSON.stringify(reviewSkillRatings.value),
    })
    reviewing.value = null
    await Promise.all([loadInbox(), loadMySubmissions()])
  } catch (e) {
    reviewError.value = t('settings.plugins.reviewFailed', { msg: String(e) })
  } finally {
    reviewSubmitting.value = false
  }
}

function parseSkills(skillsJson: string): string[] {
  try {
    const v = JSON.parse(skillsJson)
    return Array.isArray(v) ? v.map(String) : []
  } catch {
    return []
  }
}

function parseSubmission(json: string): { comment?: string; files?: { name: string; mime: string; size: number; data_b64: string }[] } {
  try {
    return JSON.parse(json) as { comment?: string; files?: { name: string; mime: string; size: number; data_b64: string }[] }
  } catch {
    return {}
  }
}

function fileDataUrl(file: { mime: string; data_b64: string }): string {
  return `data:${file.mime};base64,${file.data_b64}`
}

function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`
  return `${(n / 1024 / 1024).toFixed(1)} MB`
}

// ---- My Submissions tab --------------------------------------------------
const mySubmissions = ref<IrlSubmission[]>([])

async function loadMySubmissions() {
  try {
    mySubmissions.value = await invoke<IrlSubmission[]>('irl_list_my_submissions', {
      pluginId: null,
    })
    void ensureNames(mySubmissions.value.map((s) => s.reviewer_did).filter(Boolean) as string[])
    void ensureSkillNames(mySubmissions.value.flatMap((s) => {
      try { return Object.keys(JSON.parse(s.skill_ratings_json ?? '{}') as Record<string, number>) } catch { return [] }
    }))
    for (const s of mySubmissions.value) {
      if (s.status === 'reviewed') {
        void emitReviewFeedbackReceived({
          submissionId: s.id,
          topic: s.plugin_id,
          occurredAt: s.reviewed_at ?? s.created_at,
        }).catch(() => {})
      }
    }
  } catch (e) {
    console.error('failed to load my submissions', e)
  }
}
</script>


<template>
  <div>
    <p class="mb-6 text-sm text-muted-foreground">
      {{ $t('settings.plugins.intro') }}
    </p>

    <AppTabs
      :model-value="activeTab"
      :tabs="tabs"
      class="mb-6"
      @update:model-value="(v) => (activeTab = v as 'installed' | 'inbox' | 'my-submissions')"
    />

    <!-- ============================================================ -->
    <!-- Tab: Installed                                                -->
    <!-- ============================================================ -->
    <section v-if="activeTab === 'installed'">
      <!-- Safety & permissions posture -->
      <div
        class="mb-6 rounded-2xl border border-border bg-card/50 p-4 space-y-4"
        data-testid="plugin-safety-card"
      >
        <div class="flex flex-wrap items-center justify-between gap-2">
          <div>
            <h2 class="text-sm font-semibold text-foreground">{{ t('plugins.safeMode.heading') }}</h2>
            <p class="mt-1 text-xs text-muted-foreground">
              {{ t('plugins.safeMode.intro') }}
            </p>
          </div>
          <AppBadge v-if="safeMode" variant="warning" data-testid="safe-mode-badge">
            {{ t('plugins.safeMode.activeBadge') }}
          </AppBadge>
        </div>

        <AppAlert v-if="safeMode" variant="warning" data-testid="safe-mode-banner">
          {{ t('plugins.safeMode.activeBanner') }}
        </AppAlert>

        <div class="space-y-3 border-t border-border/50 pt-3">
          <div class="flex items-start justify-between gap-4">
            <div class="min-w-0">
              <p class="text-sm font-medium text-foreground">{{ t('plugins.safeMode.toggleLabel') }}</p>
              <p class="mt-0.5 text-xs text-muted-foreground">{{ t('plugins.safeMode.toggleDesc') }}</p>
            </div>
            <AppSwitch
              :model-value="safeMode"
              :label="t('plugins.safeMode.toggleLabel')"
              data-testid="safe-mode-switch"
              @update:model-value="toggleSafeMode"
            />
          </div>

          <div class="flex items-start justify-between gap-4">
            <div class="min-w-0">
              <p class="text-sm font-medium text-foreground">{{ t('plugins.safeMode.persistentGrantsLabel') }}</p>
              <p class="mt-0.5 text-xs text-muted-foreground">{{ t('plugins.safeMode.persistentGrantsDesc') }}</p>
            </div>
            <AppSwitch
              :model-value="allowPersistentGrants"
              :label="t('plugins.safeMode.persistentGrantsLabel')"
              data-testid="persistent-grants-switch"
              @update:model-value="togglePersistentGrants"
            />
          </div>
        </div>

        <div class="flex flex-wrap items-center justify-between gap-3 border-t border-border/50 pt-3">
          <p class="text-xs text-muted-foreground" data-testid="plugin-permission-summary">
            {{
              t('plugins.safeMode.summaryLine', {
                plugins: permissionSummary.totalPlugins,
                community: permissionSummary.communityPlugins,
                grants: permissionSummary.activeGrants,
              })
            }}
          </p>
          <AppButton
            size="sm"
            variant="outline"
            :disabled="permissionSummary.activeGrants === 0 || revokingAll"
            :loading="revokingAll"
            data-testid="revoke-all-permissions"
            @click="confirmingRevokeAll = true"
          >
            {{ t('plugins.safeMode.revokeAll') }}
          </AppButton>
        </div>

        <AppAlert v-if="safetyError" variant="error" role="alert" data-testid="plugin-safety-error">
          {{ safetyError }}
        </AppAlert>

        <p v-if="safetyStatus" class="text-xs text-success-text" role="status" aria-live="polite" data-testid="plugin-safety-status">
          {{ safetyStatus }}
        </p>
      </div>

      <div class="mb-6 rounded-2xl border border-border bg-card/50 p-4">
        <h2 class="text-sm font-semibold text-foreground">{{ $t('settings.plugins.installTitle') }}</h2>
        <p class="mt-1 text-xs text-muted-foreground">
          {{ $t('settings.plugins.installHint') }}
        </p>
        <div class="mt-3 flex gap-2">
          <AppInput
            v-model="installPath"
            :placeholder="$t('settings.plugins.installPathPlaceholder')"
            class="flex-1"
            :disabled="installing"
          />
          <AppButton :loading="installing" @click="install">{{ $t('settings.plugins.install') }}</AppButton>
        </div>
        <AppAlert v-if="installError" variant="error" class="mt-3">{{ installError }}</AppAlert>
        <AppAlert v-if="installSuccess" variant="success" class="mt-3">{{ installSuccess }}</AppAlert>
      </div>

      <div v-if="loading" class="flex justify-center p-10">
        <AppSpinner />
      </div>

      <EmptyState
        v-else-if="plugins.length === 0"
        :title="$t('settings.plugins.noneTitle')"
        :description="$t('settings.plugins.noneDesc')"
      />

      <template v-else>
        <!-- Search -->
        <div class="relative mb-4">
          <svg class="pointer-events-none absolute start-3 top-1/2 h-4 w-4 -translate-y-1/2 text-muted-foreground" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
            <path stroke-linecap="round" stroke-linejoin="round" d="M21 21l-4.35-4.35M17 11a6 6 0 11-12 0 6 6 0 0112 0z" />
          </svg>
          <input
            v-model="pluginQuery"
            type="text"
            :placeholder="$t('settings.plugins.searchPlaceholder')"
            class="w-full rounded-lg border border-border bg-background py-2 ps-9 pe-8 text-sm text-foreground outline-none focus:border-primary"
          >
          <button
            v-if="pluginQuery"
            class="absolute end-2.5 top-1/2 -translate-y-1/2 text-muted-foreground hover:text-foreground"
            :aria-label="$t('settings.plugins.clearSearch')"
            @click="pluginQuery = ''"
          >
            <svg class="h-3.5 w-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
              <path stroke-linecap="round" stroke-linejoin="round" d="M6 18L18 6M6 6l12 12" />
            </svg>
          </button>
        </div>

        <p v-if="filteredPlugins.length === 0" class="py-8 text-center text-sm text-muted-foreground">
          {{ $t('settings.plugins.noMatch', { query: pluginQuery }) }}
        </p>

        <div class="plugin-grid">
        <div
          v-for="p in filteredPlugins"
          :key="p.plugin_cid"
          role="button"
          tabindex="0"
          class="group relative flex cursor-pointer flex-col rounded-2xl border border-border bg-card/40 p-4 text-start transition-all hover:border-primary/50 hover:bg-card/70 hover:shadow-md focus:outline-none focus-visible:ring-2 focus-visible:ring-primary"
          :class="{ 'opacity-60': !p.enabled }"
          @click="openSettings(p)"
          @keydown.enter.self="openSettings(p)"
          @keydown.space.self.prevent="openSettings(p)"
        >
          <!-- Header: thumbnail + name -->
          <div class="flex items-start gap-3">
            <div
              class="plugin-thumb flex h-14 w-14 shrink-0 items-center justify-center overflow-hidden rounded-xl text-xl font-bold text-white shadow-sm"
              :style="thumbnails[p.plugin_cid] ? undefined : { background: thumbGradient(p.plugin_cid) }"
            >
              <img
                v-if="thumbnails[p.plugin_cid]"
                :src="thumbnails[p.plugin_cid]"
                :alt="p.name"
                class="h-full w-full object-cover"
              />
              <span v-else>{{ monogram(p.name) }}</span>
            </div>
            <div class="min-w-0 flex-1">
              <h3 class="truncate text-base font-semibold text-foreground">{{ p.name }}</h3>
              <div class="mt-1 flex flex-wrap items-center gap-1.5">
                <AppBadge variant="secondary">v{{ p.version }}</AppBadge>
                <AppBadge variant="secondary">{{ $t(`plugins.source.${p.source}`) }}</AppBadge>
                <AppBadge v-if="!p.enabled" variant="warning">{{ $t('settings.plugins.disabled') }}</AppBadge>
                <AppBadge v-if="safeMode && isCommunityPlugin(p)" variant="warning" data-testid="plugin-safe-mode-paused">
                  {{ t('plugins.safeMode.pausedBySafeMode') }}
                </AppBadge>
              </div>
            </div>
          </div>

          <!-- Description -->
          <p
            v-if="manifests[p.plugin_cid]?.description"
            class="mt-3 line-clamp-3 flex-1 text-sm text-muted-foreground"
          >
            {{ manifests[p.plugin_cid]?.description }}
          </p>
          <div v-else class="flex-1" />

          <!-- Capability chips -->
          <div class="mt-3 flex flex-wrap items-center gap-1.5">
            <button
              v-for="perm in permissions[p.plugin_cid] ?? []"
              :key="perm.capability"
              type="button"
              class="group/cap inline-flex items-center gap-1 rounded-md bg-muted/30 px-1.5 py-0.5 text-[10px] text-muted-foreground transition-colors hover:bg-destructive/15 hover:text-destructive"
              :title="$t('settings.plugins.revokeHint', { capability: perm.capability, scope: perm.scope })"
              @click.stop="revoke(p, perm.capability)"
            >
              {{ perm.capability }}
              <svg class="h-2.5 w-2.5 opacity-0 transition-opacity group-hover/cap:opacity-100" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2.5">
                <path stroke-linecap="round" stroke-linejoin="round" d="M6 18L18 6M6 6l12 12" />
              </svg>
            </button>
          </div>

          <!-- Dependency relationships (auto-installed together) -->
          <div
            v-if="dependencyNames(p.plugin_cid).length || requiredByNames(p.plugin_cid).length"
            class="mt-2 flex flex-col gap-1 text-[10px] text-muted-foreground"
          >
            <div v-if="dependencyNames(p.plugin_cid).length" class="flex flex-wrap items-center gap-1">
              <span class="opacity-70">{{ $t('settings.plugins.requires') }}</span>
              <span
                v-for="dep in dependencyNames(p.plugin_cid)"
                :key="`req-${p.plugin_cid}-${dep}`"
                class="rounded-md bg-muted/30 px-1.5 py-0.5"
              >{{ dep }}</span>
            </div>
            <div v-if="requiredByNames(p.plugin_cid).length" class="flex flex-wrap items-center gap-1">
              <span class="opacity-70">{{ $t('settings.plugins.requiredBy') }}</span>
              <span
                v-for="dep in requiredByNames(p.plugin_cid)"
                :key="`reqby-${p.plugin_cid}-${dep}`"
                class="rounded-md bg-muted/30 px-1.5 py-0.5"
              >{{ dep }}</span>
            </div>
          </div>

          <!-- Actions — stop propagation so they don't open the settings page -->
          <div class="mt-4 flex items-center justify-between gap-2 border-t border-border/50 pt-3" @click.stop>
            <label class="flex items-center gap-1.5 text-xs text-muted-foreground" @click.stop>
              <input
                type="checkbox"
                :checked="p.enabled"
                class="h-4 w-4 rounded border-border accent-primary"
                @change="toggleEnabled(p)"
              />
              {{ $t('settings.plugins.enabled') }}
            </label>
            <div class="flex items-center gap-1">
              <AppButton size="sm" variant="ghost" @click.stop="openDocs(p)">
                {{ $t('plugins.settingsPage.openDocs') }}
              </AppButton>
              <AppButton
                v-if="manifests[p.plugin_cid]?.donate_url"
                size="sm"
                variant="ghost"
                @click.stop="donate(p)"
              >
                {{ $t('settings.plugins.donate') }}
              </AppButton>
              <AppButton
                v-if="p.source !== 'builtin'"
                size="sm"
                variant="danger"
                @click.stop="confirmUninstall(p)"
              >
                {{ $t('settings.plugins.uninstall') }}
              </AppButton>
            </div>
          </div>

          <!-- Open-settings affordance -->
          <span class="pointer-events-none absolute end-3 top-3 text-muted-foreground opacity-0 transition-opacity group-hover:opacity-100">
            <svg class="h-4 w-4" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
              <path stroke-linecap="round" stroke-linejoin="round" d="M9 5l7 7-7 7" />
            </svg>
          </span>
        </div>
        </div>
      </template>
    </section>

    <!-- ============================================================ -->
    <!-- Tab: Instructor Inbox (IRL Review)                            -->
    <!-- ============================================================ -->
    <section v-if="activeTab === 'inbox'">
      <p class="mb-4 text-sm text-muted-foreground">
        {{ $t('settings.plugins.inboxIntro') }}
      </p>

      <AppAlert v-if="reviewError && !reviewing" variant="error">{{ reviewError }}</AppAlert>
      <EmptyState
        v-if="pendingInbox.length === 0"
        :title="$t('settings.plugins.inboxEmptyTitle')"
        :description="$t('settings.plugins.inboxEmptyDesc')"
      />

      <ul v-else class="space-y-3">
        <li
          v-for="s in pendingInbox"
          :key="s.id"
          class="rounded-xl border border-border bg-card/40 p-4"
        >
          <div class="flex flex-wrap items-start justify-between gap-3">
            <div class="min-w-0 flex-1">
              <div class="flex items-center gap-2 text-sm">
                <AppBadge variant="warning">{{ $t('settings.plugins.pending') }}</AppBadge>
                <span class="text-muted-foreground">
                  {{ s.activity_title }}<span v-if="s.review_course_id"> · {{ s.review_reason ? $t('instructor.workspace.' + s.review_reason) : s.review_type }}</span>
                </span>
              </div>
              <p class="mt-1 text-[11px] text-muted-foreground">
                {{ $t('settings.plugins.submitted', { date: new Date(s.created_at).toLocaleString() }) }}
              </p>
            </div>
            <AppButton size="sm" @click="openReview(s)">{{ $t('settings.plugins.open') }}</AppButton>
          </div>
        </li>
      </ul>
    </section>

    <!-- ============================================================ -->
    <!-- Tab: My Submissions                                           -->
    <!-- ============================================================ -->
    <section v-if="activeTab === 'my-submissions'">
      <p class="mb-4 text-sm text-muted-foreground">
        {{ $t('settings.plugins.mySubmissionsIntro') }}
      </p>

      <EmptyState
        v-if="mySubmissions.length === 0"
        :title="$t('settings.plugins.mySubmissionsEmptyTitle')"
        :description="$t('settings.plugins.mySubmissionsEmptyDesc')"
      />

      <ul v-else class="space-y-3">
        <li
          v-for="s in mySubmissions"
          :key="s.id"
          class="rounded-xl border border-border bg-card/40 p-4"
        >
          <div class="flex items-center gap-2 text-sm">
            <AppBadge
              :variant="s.status === 'reviewed' ? 'success' : s.status === 'rejected' ? 'warning' : 'secondary'"
            >
              {{ s.status }}
            </AppBadge>
            <span v-if="s.status === 'reviewed' && s.score !== null" class="font-medium">
              {{ Math.round((s.score ?? 0) * 100) }}%
            </span>
            <span class="text-muted-foreground text-xs">
              · {{ new Date(s.created_at).toLocaleString() }}
            </span>
          </div>
          <p v-if="s.feedback" class="mt-2 text-sm text-foreground">{{ s.feedback }}</p>
          <div
            v-if="s.skill_ratings_json"
            class="mt-2 grid grid-cols-2 gap-x-4 gap-y-1 text-xs"
          >
            <template
              v-for="(rating, skill) in (() => { try { return JSON.parse(s.skill_ratings_json ?? '{}') as Record<string, number> } catch { return {} } })()"
              :key="skill"
            >
              <span class="text-muted-foreground">{{ skillName(String(skill)) }}</span>
              <span class="text-foreground text-end">{{ Math.round((rating || 0) * 100) }}%</span>
            </template>
          </div>
        </li>
      </ul>
    </section>

    <!-- ============================================================ -->
    <!-- Modals                                                        -->
    <!-- ============================================================ -->

    <ConfirmDialog
      :open="confirmingRevokeAll"
      :title="t('plugins.safeMode.revokeAllTitle')"
      :message="t('plugins.safeMode.revokeAllBody', { count: permissionSummary.activeGrants })"
      :confirm-label="t('plugins.safeMode.revokeAll')"
      confirm-variant="danger"
      :loading="revokingAll"
      @cancel="confirmingRevokeAll = false"
      @confirm="doRevokeAllPermissions"
    />

    <AppModal
      v-if="uninstallTarget"
      :open="!!uninstallTarget"
      :title="$t('settings.plugins.uninstallTitle')"
      @close="uninstallTarget = null"
    >
      <p class="text-sm">
        {{ $t('settings.plugins.uninstallBody', { name: uninstallTarget.name, version: uninstallTarget.version }) }}
      </p>
      <template #footer>
        <AppButton variant="ghost" @click="uninstallTarget = null">{{ $t('common.actions.cancel') }}</AppButton>
        <AppButton variant="danger" @click="doUninstall">{{ $t('settings.plugins.uninstall') }}</AppButton>
      </template>
    </AppModal>

    <AppModal
      v-if="reviewing"
      :open="!!reviewing"
      :title="$t('settings.plugins.reviewTitle')"
      @close="reviewing = null"
    >
      <div class="space-y-4">
        <div>
          <p class="text-xs text-muted-foreground">
            {{ $t('settings.plugins.reviewFrom', { name: learnerName.of(reviewing.learner_did), date: new Date(reviewing.created_at).toLocaleString() }) }}
          </p>
          <p
            v-if="parseSubmission(reviewing.submission_json).comment"
            class="mt-2 text-sm"
          >
            “{{ parseSubmission(reviewing.submission_json).comment }}”
          </p>
        </div>

        <div v-if="(parseSubmission(reviewing.submission_json).files?.length ?? 0) > 0">
          <h4 class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
            {{ $t('settings.plugins.attachedFiles') }}
          </h4>
          <ul class="mt-2 space-y-2">
            <li
              v-for="(file, i) in parseSubmission(reviewing.submission_json).files ?? []"
              :key="i"
              class="rounded-md border border-border/40 bg-background/30 p-2"
            >
              <div class="flex items-center justify-between text-xs">
                <span class="font-medium">{{ file.name }}</span>
                <span class="text-muted-foreground">{{ formatBytes(file.size) }} · {{ file.mime }}</span>
              </div>
              <a
                v-if="file.mime.startsWith('image/')"
                :href="fileDataUrl(file)"
                target="_blank"
                rel="noopener"
              >
                <img
                  :src="fileDataUrl(file)"
                  :alt="file.name"
                  class="mt-2 max-h-48 rounded-md object-contain"
                />
              </a>
              <video
                v-else-if="file.mime.startsWith('video/')"
                controls
                :src="fileDataUrl(file)"
                class="mt-2 w-full max-h-48 rounded-md"
              />
              <audio
                v-else-if="file.mime.startsWith('audio/')"
                controls
                :src="fileDataUrl(file)"
                class="mt-2 w-full"
              />
              <a
                v-else
                :href="fileDataUrl(file)"
                :download="file.name"
                class="mt-2 inline-block text-xs text-primary hover:underline"
              >
                {{ $t('settings.plugins.download') }}
              </a>
            </li>
          </ul>
        </div>

        <div>
          <label class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
            {{ $t('settings.plugins.overallScore') }}
          </label>
          <div class="mt-1 flex items-center gap-3">
            <input
              v-model.number="reviewScore"
              type="range"
              min="0"
              max="1"
              step="0.01"
              class="flex-1"
            />
            <span class="w-12 text-end font-medium">{{ Math.round(reviewScore * 100) }}%</span>
          </div>
        </div>

        <div>
          <label class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
            {{ $t('settings.plugins.perSkillRatings') }}
          </label>
          <div v-if="parseSkills(reviewing.skills_json).length === 0" class="mt-2 text-xs text-muted-foreground">
            {{ $t('settings.plugins.noSkills') }}
          </div>
          <div v-else class="mt-2 space-y-2">
            <div
              v-for="skill in parseSkills(reviewing.skills_json)"
              :key="skill"
              class="flex items-center gap-3"
            >
              <span class="w-32 text-sm">{{ skillName(skill) }}</span>
              <input
                v-model.number="reviewSkillRatings[skill]"
                type="range"
                min="0"
                max="1"
                step="0.01"
                class="flex-1"
              />
              <span class="w-12 text-end text-sm">
                {{ Math.round((reviewSkillRatings[skill] ?? 0) * 100) }}%
              </span>
            </div>
          </div>
        </div>

        <div>
          <label class="text-xs font-semibold uppercase tracking-wide text-muted-foreground">
            {{ $t('settings.plugins.feedback') }}
          </label>
          <AppTextarea
            v-model="reviewFeedback"
            class="mt-1"
            :rows="4"
            :placeholder="$t('settings.plugins.feedbackPlaceholder')"
          />
        </div>

        <AppAlert v-if="reviewError" variant="error">{{ reviewError }}</AppAlert>
      </div>

      <template #footer>
        <AppButton variant="ghost" @click="reviewing = null">{{ $t('common.actions.cancel') }}</AppButton>
        <AppButton :loading="reviewSubmitting" @click="submitReview">{{ $t('settings.plugins.postReview') }}</AppButton>
      </template>
    </AppModal>
  </div>
</template>

<style scoped>
/* Responsive plugin card grid — auto-fills columns by available width. */
.plugin-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(min(100%, 280px), 1fr));
  gap: 0.85rem;
}

/* Clamp the card description to 3 lines. */
.line-clamp-3 {
  display: -webkit-box;
  -webkit-line-clamp: 3;
  -webkit-box-orient: vertical;
  overflow: hidden;
}
</style>

<script setup lang="ts">
import PresenceSettings from '@/components/settings/PresenceSettings.vue'
import { usePresence } from '@/composables/usePresence'
import { ref, computed, onMounted, nextTick, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter, useRoute } from 'vue-router'
import { usePhoneTopBar } from '@/composables/usePhoneTopBar'
import { useLocalApi } from '@/composables/useLocalApi'
import { useAuth } from '@/composables/useAuth'
import { useProfiles } from '@/composables/useProfiles'
import { useP2P } from '@/composables/useP2P'
import { useSetting } from '@/composables/useSettings'
import { markRecoveryPhraseBackedUp } from '@/composables/useApplications'
import { useSettingsHub, SETTINGS_TIERS } from '@/composables/useSettingsHub'
import { useSettleIn } from '@/composables/useMotion'
import {
  biometricCredentialExists,
  biometricSupported,
  clearBiometricVaultPassword,
  getBiometricStatus,
  storeVaultPasswordForBiometric,
} from '@/composables/useBiometricVault'
import { AppButton, AppInput, AppTextarea, AppModal, AppAlert, AppSwitch } from '@/components/ui'
import AppearancePanel from '@/components/settings/AppearancePanel.vue'
import NavigationPersonalizationPanel from '@/components/settings/NavigationPersonalizationPanel.vue'
import WidgetConfigPanel from '@/components/settings/WidgetConfigPanel.vue'
import WorkspacesPanel from '@/components/settings/WorkspacesPanel.vue'
import AutomationPanel from '@/components/settings/AutomationPanel.vue'
import KeyboardGesturesSettingsPanel from '@/components/settings/KeyboardGesturesSettingsPanel.vue'
import ReaderFocusControls from '@/components/course/ReaderFocusControls.vue'
import ProfileAvatar from '@/components/profile/ProfileAvatar.vue'
import DeveloperSeedsPanel from '@/components/settings/DeveloperSeedsPanel.vue'
import AdvancedSettingsPanel from '@/components/settings/AdvancedSettingsPanel.vue'
import PersonhoodLabPanel from '@/components/settings/PersonhoodLabPanel.vue'
import RelayManager from '@/components/settings/RelayManager.vue'
import UpdatePanel from '@/components/settings/UpdatePanel.vue'
import NotificationsPanel from '@/components/settings/NotificationsPanel.vue'
import PluginsPanel from '@/components/settings/PluginsPanel.vue'
import SearchPackSetting from '@/components/settings/SearchPackSetting.vue'
import PluginSettingsView from '@/components/settings/PluginSettingsView.vue'
import GuardianPanel from '@/components/settings/GuardianPanel.vue'
import OrganisationsSettings from '@/components/organisations/OrganisationsSettings.vue'
import CloudOriginField from '@/components/settings/CloudOriginField.vue'
import IntegrityHistorySection from '@/components/integrity/IntegrityHistorySection.vue'
import AssistantAccessPanel from '@/components/settings/AssistantAccessPanel.vue'
import PrivacyDisclosurePanel from '@/components/settings/PrivacyDisclosurePanel.vue'
import SearchHistoryPrivacy from '@/components/settings/SearchHistoryPrivacy.vue'
import LanguageSelector from '@/components/settings/LanguageSelector.vue'
import type { SettingsSectionId } from '@/composables/useSettingsModal'
import type { Identity, PluginSettingsIndexEntry, SeedCatalog } from '@/types'
import { matchesAllTerms, searchPlugins, searchTerms, type PluginSearchResult } from '@/utils/settingsSearch'
import { pluginMonogram, pluginThumbGradient } from '@/utils/pluginThumb'
import { generateAvatarSeed } from '@/utils/profileAvatar'
import { errorMessage } from '@/utils/errorMessage'

const { t } = useI18n()
const presenceMine = usePresence().mine
const { invoke } = useLocalApi()
const { identity, lockVault: authLock, exportMnemonic: authExport, refreshProfile } = useAuth()
const { activeProfileId, activeProfile, profiles, setProfileAvatar, deleteProfile } = useProfiles()
const { status: p2pStatus, refreshStatus: refreshP2pStatus } = useP2P()
const {
  tier: hubTier,
  changedCount,
  isFavorite: isHubFavorite,
  toggleFavorite: toggleHubFavorite,
  filterEntries: filterHubEntries,
} = useSettingsHub()
const router = useRouter()
const route = useRoute()

// ---- Section nav metadata + search index ----
interface SectionMeta {
  id: SettingsSectionId
  label: string
  desc: string
  /** Free-text terms the search box matches against, beyond label/desc. */
  keywords: string[]
  /** Groups a search can land on: when every search term occurs in one of
   *  these, opening the section scrolls to that group (`?group=<id>`). */
  groups?: { id: string, keywords: string[] }[]
}
const developerEnabled = ref(false)
const localDecisionsOnly = useSetting<boolean>('dev.local_decisions_only')
const savingDecisionSetting = ref(false)
const decisionSettingError = ref('')

async function setLocalDecisionsOnly(enabled: boolean) {
  savingDecisionSetting.value = true
  decisionSettingError.value = ''
  try {
    await localDecisionsOnly.set(enabled)
  } catch (error) {
    decisionSettingError.value = String(error)
  } finally {
    savingDecisionSetting.value = false
  }
}

// Heroicons outline paths (24px, stroke), one per settings section.
const SECTION_ICONS: Record<SettingsSectionId, string> = {
  account: 'M16 7a4 4 0 11-8 0 4 4 0 018 0zM12 14c-4.418 0-8 2.239-8 5v1h16v-1c0-2.761-3.582-5-8-5z',
  security: 'M12 11c-1.105 0-2 .895-2 2 0 .738.4 1.38 1 1.723V17h2v-2.277c.6-.343 1-.985 1-1.723 0-1.105-.895-2-2-2zM6 10V8a6 6 0 1112 0v2M5 10h14v10H5V10z',
  personalization: 'M7 21a4 4 0 01-4-4 4 4 0 014-4h1m11-7l-7 7m0 0l-3-3m3 3v6a4 4 0 11-4-4',
  system: 'M9.75 17L9 20l-1 1h8l-1-1-.75-3M3 13h18M5 17h14a2 2 0 002-2V5a2 2 0 00-2-2H5a2 2 0 00-2 2v10a2 2 0 002 2z',
  plugins: 'M14.7 6.3a1 1 0 001.4 0l1.6-1.6a1 1 0 011.4 1.4l-1.6 1.6a1 1 0 000 1.4l3 3a1 1 0 010 1.4l-1.6 1.6a1 1 0 01-1.4 0l-3-3a1 1 0 00-1.4 0L9 17a4 4 0 11-5.6-5.6L9 6a1 1 0 011.4 0l4.3 4.3',
  guardian: 'M17 20h5v-2a3 3 0 00-5.356-1.857M17 20H7m10 0v-2c0-.656-.126-1.283-.356-1.857M7 20H2v-2a3 3 0 015.356-1.857M7 20v-2c0-.656.126-1.283.356-1.857m0 0a5.002 5.002 0 019.288 0M15 7a3 3 0 11-6 0 3 3 0 016 0zm6 3a2 2 0 11-4 0 2 2 0 014 0zM7 10a2 2 0 11-4 0 2 2 0 014 0z',
  integrity: 'M9 12l2 2 4-4m5.618-4.016A11.955 11.955 0 0112 2.944a11.955 11.955 0 01-8.618 3.04A12.02 12.02 0 003 9c0 5.591 3.824 10.29 9 11.622 5.176-1.332 9-6.03 9-11.622 0-1.042-.133-2.052-.382-3.016z',
  organisations: 'M8 14v3m4-3v3m4-3v3M3 21h18M3 10h18M3 7l9-4 9 4M4 10h16v11H4V10z',
  assistants: 'M5 3v4M3 5h4M6 17v4m-2-2h4m5-16l2.286 6.857L21 12l-5.714 2.143L13 21l-2.286-6.857L5 12l5.714-2.143L13 3z',
  advanced: 'M12 6V4m0 2a2 2 0 100 4m0-4a2 2 0 110 4m-6 8a2 2 0 100-4m0 4a2 2 0 110-4m0 4v2m0-6V4m6 6v10m6-2a2 2 0 100-4m0 4a2 2 0 110-4m0 4v2m0-6V4',
  developer: 'M10 20l4-16m4 4l4 4-4 4M6 16l-4-4 4-4',
}
const SECTION_IDS: SettingsSectionId[] = [
  'account', 'security', 'personalization', 'system', 'plugins', 'guardian', 'integrity',
  'organisations', 'assistants', 'advanced', 'developer',
]
function isSettingsSectionId(id: string): id is SettingsSectionId {
  return (SECTION_IDS as readonly string[]).includes(id)
}
const SECTIONS = computed<SectionMeta[]>(() => [
  ...(developerEnabled.value ? [{ id: 'developer' as const, label: 'Developer', desc: 'Test data and selective seeding', keywords: ['seed', 'test', 'demo', 'resources', 'Jev', t('settings.developer.localDecisions')] }] : []),
  { id: 'account', label: t('settings.nav.sections.account.label'), desc: t('settings.nav.sections.account.desc'),
    keywords: ['display name', 'bio', 'stake address', 'payment address', 'peer id', 'profile hash', 'publish', 'did'] },
  { id: 'security', label: t('settings.nav.sections.security.label'), desc: t('settings.nav.sections.security.desc'),
    keywords: ['recovery phrase', 'mnemonic', 'export', 'seed', 'lock wallet', 'vault', 'biometric', 'touch id', 'face id', 'password',
               'search history', 'recent searches', 'clear', 'privacy', 'credential sharing', 'disclosure', 'disclosure history', 'selective disclosure', 'stop sharing', 'public profile'],
    // Search history sits below the disclosure controls, so its terms land on it directly.
    groups: [{ id: 'search-history', keywords: ['search history', 'recent searches', 'clear search'] },
             { id: 'privacy', keywords: ['privacy', 'search history', 'recent searches', 'clear', 'credential sharing', 'disclosure', 'disclosure history', 'selective disclosure', 'stop sharing', 'public profile'] }] },
  { id: 'personalization', label: t('settings.nav.sections.personalization.label'), desc: t('settings.nav.sections.personalization.desc'),
    keywords: ['language', 'locale', 'translation', 'idioma', 'langue', 'भाषा', 'motion', 'animation', 'reduced', 'theme', 'light', 'dark', 'system', 'appearance', 'accent', 'density', 'contrast', 'font', 'navigation', 'mobile tabs', 'sidebar', 'top bar', 'landing page', 'home', 'widgets', 'dashboard', 'workspaces', 'keyboard shortcuts', 'keybindings', 'hotkeys', 'touch gestures', 'gestures', 'swipe', 'double tap', 'learning', 'reader', 'focus', 'planner', 'revision', 'analytics', 'study', 'notebook', 'notifications', 'quiet hours', 'availability', 'do not disturb', 'dnd', 'urgent alerts'],
    groups: [
      { id: 'appearance', keywords: ['theme', 'accent', 'density', 'contrast', 'font', 'motion', 'haptics', 'appearance', 'progress bar', 'ask', 'chat'] },
      { id: 'navigation', keywords: ['navigation', 'tabs', 'mobile', 'sidebar', 'top bar', 'pin', 'landing'] },
      { id: 'dashboard', keywords: ['home', 'widgets', 'dashboard', 'reorder'] },
      { id: 'workspaces', keywords: ['workspace', 'workspaces', 'all learning', 'filter'] },
      { id: 'learning', keywords: ['learning', 'reader', 'focus', 'planner', 'revision', 'analytics', 'study', 'notebook'] },
      { id: 'input', keywords: ['keyboard shortcuts', 'keybindings', 'hotkeys', 'touch gestures', 'gestures', 'swipe', 'double tap'] },
      { id: 'notifications', keywords: ['notifications', 'quiet hours', 'availability', 'focus', 'do not disturb', 'dnd', 'urgent alerts'] },
    ] },
  { id: 'system', label: t('settings.nav.sections.system.label'), desc: t('settings.nav.sections.system.desc'),
    keywords: ['storage', 'disk', 'quota', 'cache', 'free space', 'evict', 'network', 'p2p', 'node', 'peers', 'sync', 'devices', 'paired devices', 'conflicts', 'offline', 'backup', 'recovery', 'encrypted backup'],
    groups: [
      { id: 'sync-backup', keywords: ['sync', 'devices', 'paired devices', 'conflicts', 'offline', 'backup', 'recovery', 'encrypted backup'] },
    ] },
  { id: 'plugins', label: t('settings.nav.sections.plugins.label'), desc: t('settings.nav.sections.plugins.desc'),
    keywords: ['plugin', 'install', 'uninstall', 'enable', 'disable', 'capability', 'donate', 'instructor', 'review', 'irl', 'music', 'safe mode', 'automation', 'rules', 'reminders', 'when', 'if', 'then'],
    groups: [
      { id: 'automation', keywords: ['automation', 'rules', 'reminders', 'when', 'if', 'then', 'review queue'] },
    ] },
  { id: 'guardian', label: t('settings.nav.sections.guardian.label'), desc: t('settings.nav.sections.guardian.desc'),
    keywords: ['guardian', 'parent', 'oversight', 'minor', 'ward', 'family', 'link', 'unlink'] },
  { id: 'integrity', label: t('settings.nav.sections.integrity.label'), desc: t('settings.nav.sections.integrity.desc'),
    keywords: ['integrity', 'sentinel', 'flagged', 'evidence', 'appeal', 'camera', 'monitoring', 'proctoring', 'delete evidence'] },
  { id: 'organisations', label: t('settings.nav.sections.organisations.label'), desc: t('settings.nav.sections.organisations.desc'),
    keywords: ['organisation', 'organization', 'employer', 'institution', 'who asked', 'who looked', 'access',
               'share', 'sync', 'revoke', 'stop sharing', 'requests', 'interview', 'offer', 'assessment', 'visibility'] },
  { id: 'assistants', label: t('settings.nav.sections.assistants.label'), desc: t('settings.nav.sections.assistants.desc'),
    keywords: ['assistant', 'mcp', 'model context protocol', 'claude', 'ai', 'local only', 'local models', 'memory', 'learning memory', 'memory proposals', 'connection', 'grant', 'revoke'] },
  { id: 'advanced', label: t('settings.nav.sections.advanced.label'), desc: t('settings.nav.sections.advanced.desc'),
    keywords: ['advanced', 'all settings', 'sync', 'sentinel', 'notifications', 'flags', 'delete vault', 'remove profile'] },
])

const ESSENTIAL_SECTION_IDS = new Set<SettingsSectionId>([
  'account',
  'security',
  'personalization',
  'guardian',
  'organisations',
])
const ADVANCED_SECTION_IDS = new Set<SettingsSectionId>([
  'system',
  'plugins',
  'integrity',
  'assistants',
  'advanced',
  'developer',
])
const showFavoritesOnly = ref(false)

// ---- Search ----
const searchQuery = ref('')
const filteredSections = computed<SectionMeta[]>(() => {
  const terms = searchTerms(searchQuery.value)
  return SECTIONS.value.filter((s) => {
    if (showFavoritesOnly.value && !isHubFavorite(`section:${s.id}`)) return false
    if (terms.length) {
      return matchesAllTerms([s.label, s.desc, ...s.keywords], terms)
    }
    if (!showFavoritesOnly.value) {
      if (hubTier.value === 'essentials') return ESSENTIAL_SECTION_IDS.has(s.id)
      if (hubTier.value === 'advanced') return ADVANCED_SECTION_IDS.has(s.id)
    }
    return true
  })
})

const matchingRegistrySettings = computed(() =>
  searchQuery.value.trim() ? filterHubEntries(searchQuery.value).slice(0, 8) : [],
)

// Installed plugins and their manifest-declared settings join the search.
// The index is reloaded each time a search starts, so a plugin installed or
// renamed since the page opened is found.
const pluginIndex = ref<PluginSettingsIndexEntry[]>([])
const pluginThumbs = ref<Record<string, string>>({})
async function loadPluginIndex() {
  try {
    pluginIndex.value = await invoke<PluginSettingsIndexEntry[]>('plugin_settings_index')
  } catch {
    pluginIndex.value = []
  }
}
const pluginResults = computed<PluginSearchResult[]>(() => searchPlugins(pluginIndex.value, searchQuery.value))
watch(() => searchQuery.value.trim() !== '', (searching) => {
  if (searching) void loadPluginIndex()
})
watch(pluginResults, async (results) => {
  for (const r of results) {
    if (!r.icon_path || r.plugin_cid in pluginThumbs.value) continue
    pluginThumbs.value = { ...pluginThumbs.value, [r.plugin_cid]: '' }
    const url = await invoke<string>('plugin_read_asset_data_url', { pluginCid: r.plugin_cid, path: r.icon_path }).catch(() => '')
    if (url) pluginThumbs.value = { ...pluginThumbs.value, [r.plugin_cid]: url }
  }
})
const searchHasResults = computed(
  () => filteredSections.value.length > 0 || pluginResults.value.length > 0 || matchingRegistrySettings.value.length > 0,
)

/** Open a plugin's settings page, scrolled to one setting when given. */
function openPluginSettings(cid: string, settingKey: string | null) {
  void router.push({ path: `/settings/plugins/${cid}`, query: settingKey ? { setting: settingKey } : {} })
}

/** Per-section match terms shown as chips under a section in search mode,
 *  so the user sees WHY a section matched (e.g. searching "touch id" under
 *  Security). */
function matchedKeywords(s: SectionMeta): string[] {
  const q = searchQuery.value.trim().toLowerCase()
  if (!q) return []
  const terms = q.split(/\s+/)
  return s.keywords.filter((k) => terms.some((t) => k.toLowerCase().includes(t))).slice(0, 4)
}

/** The group of `s` the current search lands on, if any. */
function matchedGroup(s: SectionMeta): string | undefined {
  const terms = searchTerms(searchQuery.value)
  if (!terms.length) return undefined
  return s.groups?.find((g) => matchesAllTerms(g.keywords, terms))?.id
}

function onSearchEnter() {
  const first = filteredSections.value[0]
  if (first) {
    setSection(first.id, matchedGroup(first))
    return
  }
  const plugin = pluginResults.value[0]
  if (plugin) openPluginSettings(plugin.plugin_cid, plugin.target_setting)
}

// Active section is driven by the route param so settings is deep-linkable
// (e.g. /settings/security) and the browser back button works.
const activeSection = computed<SettingsSectionId>(() => {
  const s = route.params.section as string | undefined
  return (s && (SECTION_IDS as string[]).includes(s) && (s !== 'developer' || developerEnabled.value))
    ? (s as SettingsSectionId)
    : 'account'
})

function setSection(id: SettingsSectionId, group?: string) {
  if (route.params.section === id && !activePluginCid.value && route.query.group === group) return
  void router.push({ path: `/settings/${id}`, query: group ? { group } : {} })
}

/** `/settings/plugins/:cid` — one plugin's settings page inside the shell. */
const activePluginCid = computed<string | null>(() =>
  activeSection.value === 'plugins' && typeof route.params.cid === 'string' && route.params.cid
    ? route.params.cid
    : null,
)

const showingSection = computed(() => typeof route.params.section === 'string' && SECTION_IDS.includes(route.params.section as SettingsSectionId))
const sectionTitle = computed(() => SECTIONS.value.find(s => s.id === activeSection.value)?.label ?? t('settings.nav.heading'))
usePhoneTopBar(() => ({
  title: showingSection.value ? sectionTitle.value : t('settings.nav.heading'),
  backTo: showingSection.value ? (activePluginCid.value ? '/settings/plugins' : '/settings') : undefined,
}))

const contentScroll = ref<HTMLElement | null>(null)
const sectionHeading = ref<HTMLElement | null>(null)
const navigationHeading = ref<HTMLElement | null>(null)
// The new section settles in where the old one stood; focus and scroll
// never wait for it.
const settleSection = useSettleIn()
// `?group=<id>` (a search that named a group) scrolls to that group instead
// of the top of the section.
function revealGroup(): boolean {
  const group = typeof route.query.group === 'string' ? route.query.group : null
  const el = group ? contentScroll.value?.querySelector<HTMLElement>(`[data-settings-group="${CSS.escape(group)}"]`) : null
  // Keep the app header and bottom bar in place when opening a deep link.
  const body = contentScroll.value
  if (el && body) body.scrollTop += el.getBoundingClientRect().top - body.getBoundingClientRect().top
  return Boolean(el)
}
watch(() => [route.params.section, route.params.cid, route.query.group], async () => {
  await nextTick()
  if (!revealGroup()) contentScroll.value?.scrollTo?.({ top: 0 })
  if (showingSection.value) sectionHeading.value?.focus({ preventScroll: true })
  else navigationHeading.value?.focus({ preventScroll: true })
  settleSection(showingSection.value ? contentScroll.value : null)
})
onMounted(async () => {
  await nextTick()
  revealGroup()
})

// ---- Profile ----
const displayName = ref('')
const bio = ref('')
const profileVisibility = ref<'public' | 'private'>('public')

// Username rename (conflict recovery or by choice).
const editingUsername = ref(false)
const newUsername = ref('')
const usernameMessage = ref('')
const usernameSaving = ref(false)
async function saveUsername() {
  usernameSaving.value = true
  usernameMessage.value = ''
  try {
    await invoke('set_username', { username: newUsername.value.trim() })
    await refreshProfile()
    editingUsername.value = false
    usernameMessage.value = t('settings.profile.usernameUpdated')
  } catch (e) {
    usernameMessage.value = `${e}`
  } finally {
    usernameSaving.value = false
  }
}
const saving = ref(false)
const message = ref('')

const publishing = ref(false)
const publishMessage = ref('')

// ---- Security ----
const showExportModal = ref(false)
const exportConfirmed = ref(false)
const exportedMnemonic = ref('')
const exportPassword = ref('')
const exportError = ref('')
const exporting = ref(false)
const locking = ref(false)
const biometricAvailable = ref(false)
const biometricEnabled = ref(false)
const biometricBusy = ref(false)
const biometricPassword = ref('')
const biometricMessage = ref('')
const biometricDiagnostics = ref('')

// ---- Storage ----
interface StorageStats {
  total_pinned_bytes: number
  quota_bytes: number
  evictable_bytes: number
  pin_count: number
  usage_percent: number | null
}

const QUOTA_OPTIONS = [
  { label: '1 GB', bytes: 1_073_741_824 },
  { label: '2 GB', bytes: 2_147_483_648 },
  { label: '5 GB', bytes: 5_368_709_120 },
  { label: '10 GB', bytes: 10_737_418_240 },
  { label: '25 GB', bytes: 26_843_545_600 },
  { label: 'Unlimited', bytes: 0 },
]

const storageStats = ref<StorageStats | null>(null)
const quotaBytes = ref(0)
const evicting = ref(false)
const storageMessage = ref('')

function formatBytes(bytes: number): string {
  if (bytes === 0) return '0 B'
  const units = ['B', 'KB', 'MB', 'GB', 'TB']
  const i = Math.floor(Math.log(bytes) / Math.log(1024))
  return `${(bytes / Math.pow(1024, i)).toFixed(i > 0 ? 1 : 0)} ${units[i]}`
}

function usageColor(percent: number | null): string {
  if (percent === null) return 'bg-primary'
  if (percent < 70) return 'bg-emerald-500'
  if (percent < 90) return 'bg-amber-500'
  return 'bg-red-500'
}

async function loadStorageStats() {
  try {
    storageStats.value = await invoke<StorageStats>('storage_stats')
    quotaBytes.value = await invoke<number>('storage_get_quota')
  } catch (e) {
    console.error('Failed to load storage stats:', e)
  }
}

async function setQuota(bytes: number) {
  try {
    await invoke('storage_set_quota', { bytes })
    quotaBytes.value = bytes
    storageMessage.value = ''
    await loadStorageStats()
  } catch (e) {
    storageMessage.value = t('settings.storage.error', { msg: String(e) })
  }
}

async function freeSpace() {
  evicting.value = true
  storageMessage.value = ''
  try {
    const result = await invoke<{ blobs_evicted: number; bytes_freed: number }>('storage_evict_now')
    if (result.blobs_evicted > 0) {
      storageMessage.value = t('settings.storage.freed', {
        size: formatBytes(result.bytes_freed),
        items: t('settings.storage.freedItems', { count: result.blobs_evicted }, result.blobs_evicted),
      })
    } else {
      storageMessage.value = t('settings.storage.nothingToFree')
    }
    await loadStorageStats()
  } catch (e) {
    storageMessage.value = t('settings.storage.error', { msg: String(e) })
  } finally {
    evicting.value = false
  }
}

// ---- Lifecycle: refresh when opened ----
async function hydrate() {
  if (identity.value) {
    displayName.value = identity.value.display_name ?? ''
    bio.value = identity.value.bio ?? ''
    profileVisibility.value = identity.value.visibility === 'private' ? 'private' : 'public'
  }
  void refreshBiometricState()
  void loadStorageStats()
  void refreshP2pStatus()
}

onMounted(() => {
  void invoke<SeedCatalog>('dev_seed_catalog').then(c => { developerEnabled.value = c.enabled }).catch(() => { developerEnabled.value = false })
  void hydrate()
})

// ---- Section actions ----
async function refreshBiometricState() {
  try {
    const [status, enabled] = await Promise.all([
      getBiometricStatus(),
      activeProfileId.value ? biometricCredentialExists(activeProfileId.value) : Promise.resolve(false),
    ])
    biometricAvailable.value = status.isAvailable
    biometricEnabled.value = enabled
    biometricDiagnostics.value = status.error
      ? (status.errorCode
          ? t('settings.security.statusErrorCode', { code: status.errorCode, msg: status.error })
          : t('settings.security.statusError', { msg: status.error }))
      : ''
  } catch {
    biometricAvailable.value = false
    biometricEnabled.value = false
    biometricDiagnostics.value = ''
  }
}

async function saveProfile() {
  if (!displayName.value.trim()) {
    message.value = t('settings.profile.displayNameRequired')
    return
  }
  saving.value = true
  message.value = ''
  try {
    await invoke<Identity>('update_profile', {
      update: {
        display_name: displayName.value.trim(),
        bio: bio.value || null,
        visibility: profileVisibility.value,
      },
    })
    await refreshProfile()
    message.value = t('settings.profile.updated')
  } catch (e) {
    message.value = t('settings.profile.error', { msg: String(e) })
  } finally {
    saving.value = false
  }
}

async function publishProfile() {
  publishing.value = true
  publishMessage.value = ''
  try {
    await invoke('publish_profile')
    publishMessage.value = t('settings.profile.published')
    await refreshProfile()
  } catch (e) {
    publishMessage.value = t('settings.profile.error', { msg: String(e) })
  } finally {
    publishing.value = false
  }
}

function openExportModal() {
  showExportModal.value = true
  exportConfirmed.value = false
  exportedMnemonic.value = ''
  exportPassword.value = ''
  exportError.value = ''
}

function closeExportModal() {
  showExportModal.value = false
  exportedMnemonic.value = ''
  exportPassword.value = ''
  exportConfirmed.value = false
}

// `/settings/security?backup=1` (from the apply sheet) opens the recovery
// phrase export straight away.
watch(() => [route.params.section, route.query.backup], () => {
  if (route.params.section === 'security' && route.query.backup === '1') {
    openExportModal()
    void router.replace({ query: { ...route.query, backup: undefined } })
  }
}, { immediate: true })

function confirmExport() {
  exportConfirmed.value = true
  exportError.value = ''
}

async function doExport() {
  exporting.value = true
  exportError.value = ''
  try {
    exportedMnemonic.value = await authExport(exportPassword.value)
    void markRecoveryPhraseBackedUp()
  } catch (e) {
    exportError.value = String(e)
  } finally {
    exporting.value = false
    exportPassword.value = ''
  }
}

async function lockWallet() {
  locking.value = true
  try {
    await authLock()
    router.replace('/profiles')
  } catch (e) {
    console.error('Failed to lock:', e)
  } finally {
    locking.value = false
  }
}

const shufflingAvatar = ref(false)
async function shuffleProfileAvatar() {
  if (!activeProfileId.value || shufflingAvatar.value) return
  shufflingAvatar.value = true
  try {
    await setProfileAvatar(activeProfileId.value, {
      kind: 'folio',
      value: { seed: generateAvatarSeed() },
    })
  } finally {
    shufflingAvatar.value = false
  }
}

// Auth-gated vault deletion from Settings → Advanced.
const showDeleteVaultModal = ref(false)
const deleteVaultPassword = ref('')
const deletingVault = ref(false)
const deleteVaultError = ref('')

function openDeleteVaultModal() {
  deleteVaultPassword.value = ''
  deleteVaultError.value = ''
  showDeleteVaultModal.value = true
}

function closeDeleteVaultModal() {
  if (deletingVault.value) return
  showDeleteVaultModal.value = false
  deleteVaultPassword.value = ''
  deleteVaultError.value = ''
}

async function confirmDeleteVault() {
  if (!activeProfileId.value || !deleteVaultPassword.value || deletingVault.value) return
  deletingVault.value = true
  deleteVaultError.value = ''
  try {
    await deleteProfile(activeProfileId.value, deleteVaultPassword.value)
    showDeleteVaultModal.value = false
    deleteVaultPassword.value = ''
    await router.replace(profiles.value.length > 0 ? '/profiles' : '/onboarding')
  } catch (e) {
    const msg = errorMessage(e)
    deleteVaultError.value = /decrypt|password|mac|cipher|wrong|invalid/i.test(msg)
      ? t('settings.advanced.deleteVault.wrongPassword')
      : msg
  } finally {
    deletingVault.value = false
  }
}

async function enableBiometric() {
  if (!biometricPassword.value) {
    biometricMessage.value = t('settings.security.enterPasswordToEnable')
    return
  }
  biometricBusy.value = true
  biometricMessage.value = ''
  try {
    const supported = await biometricSupported()
    if (!supported) {
      biometricMessage.value = t('settings.security.biometricUnavailableRuntime')
      return
    }
    if (!activeProfileId.value) {
      biometricMessage.value = t('settings.security.noActiveProfile')
      return
    }
    const mode = await storeVaultPasswordForBiometric(activeProfileId.value, biometricPassword.value)
    biometricEnabled.value = true
    biometricPassword.value = ''
    biometricMessage.value = mode === 'secure'
      ? t('settings.security.biometricEnabledMsg')
      : t('settings.security.biometricSessionOnly')
  } catch (e) {
    const msg = String(e)
    if (msg.includes('-34018')) {
      biometricMessage.value = t('settings.security.keychainEntitlement')
    } else {
      biometricMessage.value = t('settings.security.biometricEnableFailed', { msg })
    }
  } finally {
    biometricBusy.value = false
    await refreshBiometricState()
  }
}

async function disableBiometric() {
  biometricBusy.value = true
  biometricMessage.value = ''
  try {
    if (activeProfileId.value) {
      await clearBiometricVaultPassword(activeProfileId.value)
    }
    biometricEnabled.value = false
    biometricMessage.value = t('settings.security.biometricCleared')
  } catch (e) {
    biometricMessage.value = t('settings.security.biometricClearFailed', { msg: String(e) })
  } finally {
    biometricBusy.value = false
    await refreshBiometricState()
  }
}

function gotoNetwork() {
  router.push('/network')
}

async function copyText(value: string | undefined | null) {
  if (!value) return
  try {
    await navigator.clipboard.writeText(value)
  } catch {
    // clipboard may be unavailable — silently ignore
  }
}

function onSectionClick(s: SectionMeta) {
  setSection(s.id, matchedGroup(s))
}
</script>

<template>
  <div class="settings-page flex w-full flex-1 min-h-0 flex-col md:flex-row overflow-hidden bg-background" :class="{ 'settings-page--detail': showingSection }">
            <!-- Sidebar nav -->
            <aside class="settings-sidebar min-h-0 md:w-64 md:border-e border-border bg-muted/20 flex flex-col">
              <div class="px-4 pt-3 pb-3 md:pt-5 md:pb-2.5">
                <h2 ref="navigationHeading" tabindex="-1" class="hidden md:block md:text-sm font-semibold md:tracking-wide md:uppercase text-foreground md:text-muted-foreground mb-4">
                  {{ $t('settings.nav.heading') }}
                </h2>
                <!-- Search -->
                <div class="relative">
                  <svg class="pointer-events-none absolute start-2.5 top-1/2 h-4 w-4 -translate-y-1/2 text-muted-foreground" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                    <path stroke-linecap="round" stroke-linejoin="round" d="M21 21l-4.35-4.35M17 11a6 6 0 11-12 0 6 6 0 0112 0z" />
                  </svg>
                  <input
                    v-model="searchQuery"
                    type="search"
                    :aria-label="$t('settings.nav.searchPlaceholder')"
                    :placeholder="$t('settings.nav.searchPlaceholder')"
                    class="w-full rounded-lg border border-border bg-background h-11 min-h-11 md:h-auto py-2 ps-8 pe-11 text-base md:text-sm text-foreground outline-none focus:border-primary"
                    @keyup.enter="onSearchEnter"
                  >
                  <button
                    v-if="searchQuery"
                    class="absolute end-0 top-1/2 -translate-y-1/2 flex h-11 w-11 items-center justify-center text-muted-foreground hover:text-foreground"
                    :aria-label="$t('settings.nav.clearSearch')"
                    @click="searchQuery = ''"
                  >
                    <svg class="h-3.5 w-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                      <path stroke-linecap="round" stroke-linejoin="round" d="M6 18L18 6M6 6l12 12" />
                    </svg>
                  </button>
                </div>

              </div>

              <!-- Phones scroll the hub filters away with the list, keeping only
                   search pinned; wider screens keep them pinned above the list. -->
              <div data-settings-list class="min-h-0 flex-1 overflow-y-auto md:flex md:flex-col md:overflow-hidden">
                <!-- Settings Hub: Essentials / Advanced / All + Favorites + Changed -->
                <div class="space-y-2 px-4 pb-3 md:shrink-0">
                  <div class="grid grid-cols-3 rounded-lg border border-border bg-background/70 p-0.5 text-xs md:text-[11px]" role="group" :aria-label="$t('settings.hub.tierLabel')">
                    <button
                      v-for="mode in SETTINGS_TIERS"
                      :key="mode"
                      type="button"
                      class="min-h-11 rounded-md py-1 font-medium transition-colors md:min-h-0"
                      :class="hubTier === mode && !showFavoritesOnly
                        ? 'bg-primary text-primary-foreground'
                        : 'text-muted-foreground hover:text-foreground'"
                      :aria-pressed="hubTier === mode && !showFavoritesOnly"
                      :data-testid="`hub-tier-${mode}`"
                      @click="hubTier = mode; showFavoritesOnly = false"
                    >
                      {{ mode === 'essentials' ? $t('settings.hub.tierEssentials') : mode === 'advanced' ? $t('settings.hub.tierAdvanced') : $t('settings.hub.tierAll') }}
                    </button>
                  </div>
                  <div class="flex items-center gap-1.5">
                    <button
                      type="button"
                      class="min-h-11 flex-1 rounded-md border px-2 py-1 text-xs font-medium transition-colors md:min-h-0 md:text-[11px]"
                      :class="showFavoritesOnly
                        ? 'border-primary bg-primary/10 text-primary-text'
                        : 'border-border text-muted-foreground hover:text-foreground'"
                      :aria-pressed="showFavoritesOnly"
                      data-testid="hub-filter-favorites"
                      @click="showFavoritesOnly = !showFavoritesOnly"
                    >
                      <span aria-hidden="true">★</span> {{ $t('settings.hub.filterFavorites') }}
                    </button>
                    <button
                      type="button"
                      class="min-h-11 flex-1 rounded-md border border-border px-2 py-1 text-xs font-medium text-muted-foreground hover:text-foreground transition-colors md:min-h-0 md:text-[11px]"
                      data-testid="hub-filter-changed"
                      @click="setSection('advanced')"
                    >
                      {{ $t('settings.hub.filterChanged', { count: changedCount }) }}
                    </button>
                  </div>
                </div>

              <nav class="px-3 pb-4 md:min-h-0 md:flex-1 md:overflow-y-auto md:px-2" :aria-label="$t('settings.nav.heading')">
                <span id="settings-fav-action" hidden>{{ $t('settings.hub.favoriteAdd') }}</span>
                <p v-if="!searchHasResults" class="px-3 py-4 text-xs text-muted-foreground">
                  {{ $t('settings.nav.noMatch', { query: searchQuery }) }}
                </p>
                <div
                  v-for="s in filteredSections"
                  :key="s.id"
                  class="flex items-center gap-1"
                >
                  <button
                    class="settings-nav-item pressable selection-indicator flex-1 min-w-0"
                    :class="{ 'settings-nav-item--active': activeSection === s.id && showingSection }"
                    :aria-current="activeSection === s.id && showingSection ? 'page' : undefined"
                    @click="onSectionClick(s)"
                  >
                    <span class="settings-nav-icon" aria-hidden="true">
                      <svg class="w-4 h-4" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75">
                        <path stroke-linecap="round" stroke-linejoin="round" :d="SECTION_ICONS[s.id]" />
                      </svg>
                    </span>
                    <span class="flex flex-1 flex-col text-start min-w-0">
                      <span :id="`settings-section-label-${s.id}`" class="text-sm font-medium truncate">{{ s.label }}</span>
                      <span class="mt-1 text-xs leading-relaxed text-muted-foreground md:truncate md:text-[11px]">{{ s.desc }}</span>
                      <span v-if="matchedKeywords(s).length" class="flex flex-wrap gap-1 mt-1">
                        <span
                          v-for="kw in matchedKeywords(s)"
                          :key="kw"
                          class="rounded bg-primary/10 px-1.5 py-0.5 text-[10px] text-primary-text"
                        >{{ kw }}</span>
                      </span>
                    </span>
                    <svg class="h-4 w-4 shrink-0 text-muted-foreground md:hidden rtl:rotate-180" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" aria-hidden="true"><path d="m9 5 7 7-7 7" /></svg>
                  </button>
                  <button
                    type="button"
                    class="flex h-11 w-11 shrink-0 items-center justify-center rounded-md text-sm transition-colors md:h-auto md:w-auto md:px-1.5 md:py-1 md:text-xs"
                    :class="isHubFavorite(`section:${s.id}`) ? 'text-warning' : 'text-muted-foreground/50 hover:text-muted-foreground md:text-muted-foreground/30'"
                    :aria-labelledby="`settings-fav-action settings-section-label-${s.id}`"
                    :aria-pressed="isHubFavorite(`section:${s.id}`)"
                    :data-testid="`hub-fav-section-${s.id}`"
                    @click.stop="toggleHubFavorite(`section:${s.id}`)"
                  >
                    <span aria-hidden="true">{{ isHubFavorite(`section:${s.id}`) ? '★' : '☆' }}</span>
                  </button>
                </div>

                <!-- Search mode: matching individual settings keys -->
                <div v-if="matchingRegistrySettings.length" class="mt-2">
                  <p class="px-3 pb-1 pt-2 text-[11px] font-semibold uppercase tracking-wide text-muted-foreground">
                    {{ $t('settings.hub.matchingSettings') }}
                  </p>
                  <button
                    v-for="entry in matchingRegistrySettings"
                    :key="entry.key"
                    type="button"
                    class="settings-nav-item pressable w-full"
                    @click="setSection('advanced')"
                  >
                    <span class="flex flex-1 flex-col text-start min-w-0">
                      <span class="text-xs font-medium truncate text-foreground">{{ entry.label }}</span>
                      <span class="text-[11px] truncate text-muted-foreground">{{ entry.category }} · {{ entry.key }}</span>
                    </span>
                  </button>
                </div>

                <!-- Search mode: installed plugins and their settings -->
                <div v-if="pluginResults.length" role="group" aria-labelledby="settings-plugin-results" class="mt-2">
                  <p id="settings-plugin-results" class="px-3 pb-1 pt-3 text-[11px] font-semibold uppercase tracking-wide text-muted-foreground">
                    {{ $t('settings.nav.sections.plugins.label') }}
                  </p>
                  <div v-for="r in pluginResults" :key="r.plugin_cid">
                    <button
                      class="settings-nav-item pressable selection-indicator"
                      :class="{ 'settings-nav-item--active': activePluginCid === r.plugin_cid }"
                      :aria-current="activePluginCid === r.plugin_cid ? 'page' : undefined"
                      @click="openPluginSettings(r.plugin_cid, r.target_setting)"
                    >
                      <span
                        class="settings-nav-icon settings-plugin-thumb"
                        aria-hidden="true"
                        :style="pluginThumbs[r.plugin_cid] ? undefined : { background: pluginThumbGradient(r.plugin_cid) }"
                      >
                        <img v-if="pluginThumbs[r.plugin_cid]" :src="pluginThumbs[r.plugin_cid]" alt="" class="h-full w-full object-cover">
                        <span v-else>{{ pluginMonogram(r.name) }}</span>
                      </span>
                      <span class="flex flex-1 flex-col text-start min-w-0">
                        <span class="text-sm font-medium truncate">{{ r.name }}</span>
                        <span v-if="r.description" class="mt-1 text-xs leading-relaxed text-muted-foreground md:truncate md:text-[11px]">{{ r.description }}</span>
                      </span>
                      <svg class="h-4 w-4 shrink-0 text-muted-foreground md:hidden rtl:rotate-180" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" aria-hidden="true"><path d="m9 5 7 7-7 7" /></svg>
                    </button>
                    <span v-if="r.matched_settings.length" class="settings-plugin-matches flex flex-wrap gap-1 pb-2">
                      <button
                        v-for="m in r.matched_settings"
                        :key="m.key"
                        type="button"
                        class="settings-setting-chip pressable rounded bg-primary/10 px-1.5 py-0.5 text-[10px] text-primary-text hover:bg-primary/20"
                        :aria-label="$t('plugins.settingsPage.openSetting', { setting: m.label, plugin: r.name })"
                        @click="openPluginSettings(r.plugin_cid, m.key)"
                      >{{ m.label }}</button>
                    </span>
                  </div>
                </div>
              </nav>
              </div>
            </aside>

            <!-- Content panel -->
            <section class="settings-content flex-1 flex flex-col min-w-0 min-h-0">
              <header class="settings-section-header hidden md:block shrink-0 border-b border-border px-4 py-3 md:px-6 md:py-4">
                <router-link v-if="activePluginCid" to="/settings/plugins" class="mb-1 inline-flex min-h-11 md:min-h-0 items-center gap-1 text-sm font-medium text-primary">
                  <svg class="h-5 w-5 md:h-4 md:w-4 rtl:rotate-180" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" aria-hidden="true"><path d="m15 5-7 7 7 7" /></svg>
                  {{ $t('plugins.settingsPage.back') }}
                </router-link>
                <h3 ref="sectionHeading" tabindex="-1" class="text-xl md:text-base font-semibold text-foreground outline-none">
                  {{ sectionTitle }}
                </h3>
              </header>

              <div ref="contentScroll" data-settings-body class="settings-body min-h-0 flex-1 overflow-y-auto px-4 py-5 md:px-6 space-y-7" :class="{ 'settings-body--developer': activeSection === 'developer' && developerEnabled }">
                <!-- ──────────── Account & Identity ──────────── -->
                <template v-if="activeSection === 'account'">
                  <div>
                    <h4 class="settings-group-title">{{ $t('settings.profile.title') }}</h4>
                    <div class="space-y-4">
                      <div v-if="activeProfile" class="flex items-center gap-4">
                        <ProfileAvatar
                          :avatar="activeProfile.avatar"
                          :fallback-name="displayName || activeProfile.display_name"
                          :color="activeProfile.color"
                          :seed="activeProfile.id"
                          :size="56"
                        />
                        <div class="min-w-0 flex-1">
                          <div class="text-sm font-medium text-foreground">{{ $t('settings.profile.avatarLabel') }}</div>
                          <p class="text-xs text-muted-foreground">{{ $t('settings.profile.avatarHint') }}</p>
                        </div>
                        <AppButton size="sm" variant="outline" :loading="shufflingAvatar" @click="shuffleProfileAvatar">
                          {{ $t('settings.profile.shuffleAvatar') }}
                        </AppButton>
                      </div>
                      <div>
                        <label class="label text-xs text-muted-foreground">{{ $t('settings.profile.usernameLabel') }}</label>
                        <div v-if="!editingUsername" class="flex flex-wrap items-center gap-2">
                          <span class="rounded-md border border-border bg-muted/40 px-3 py-2 text-sm text-foreground">
                            @{{ identity?.username ?? '—' }}
                          </span>
                          <AppButton variant="ghost" size="xs" @click="editingUsername = true; newUsername = identity?.username ?? ''">
                            {{ $t('settings.profile.change') }}
                          </AppButton>
                          <span class="text-xs text-muted-foreground">{{ $t('settings.profile.findYou') }}</span>
                        </div>
                        <div v-else class="flex flex-wrap items-center gap-2">
                          <AppInput v-model="newUsername" :placeholder="$t('settings.profile.newHandlePlaceholder')" />
                          <AppButton size="sm" :loading="usernameSaving" @click="saveUsername">{{ $t('common.actions.save') }}</AppButton>
                          <AppButton variant="ghost" size="sm" @click="editingUsername = false">{{ $t('common.actions.cancel') }}</AppButton>
                        </div>
                        <p v-if="usernameMessage" class="mt-1 text-xs text-muted-foreground">{{ usernameMessage }}</p>
                        <p v-if="editingUsername" class="mt-1 text-xs text-warning-text">
                          {{ $t('settings.profile.usernameWarning') }}
                        </p>
                      </div>
                      <AppInput
                        v-model="displayName"
                        :label="$t('settings.profile.displayNameLabel')"
                        :placeholder="$t('settings.profile.displayNamePlaceholder')"
                      />
                      <AppTextarea
                        v-model="bio"
                        :label="$t('settings.profile.bioLabel')"
                        :placeholder="$t('settings.profile.bioPlaceholder')"
                      />
                      <div>
                        <label class="label text-xs text-muted-foreground">{{ $t('settings.profile.visibilityLabel') }}</label>
                        <div class="flex gap-2">
                          <button
                            class="vis-option pressable"
                            :class="{ 'vis-option--active': profileVisibility === 'public' }"
                            :aria-pressed="profileVisibility === 'public'"
                            @click="profileVisibility = 'public'"
                          >
                            🌐 {{ $t('settings.profile.public') }}
                            <span class="vis-desc">{{ $t('settings.profile.publicDesc') }}</span>
                          </button>
                          <button
                            class="vis-option pressable"
                            :class="{ 'vis-option--active': profileVisibility === 'private' }"
                            :aria-pressed="profileVisibility === 'private'"
                            @click="profileVisibility = 'private'"
                          >
                            🔒 {{ $t('settings.profile.private') }}
                            <span class="vis-desc">{{ $t('settings.profile.privateDesc') }}</span>
                          </button>
                        </div>
                      </div>
                      <div class="flex flex-wrap items-center gap-3">
                        <AppButton :loading="saving" @click="saveProfile">
                          {{ $t('settings.profile.save') }}
                        </AppButton>
                        <AppButton variant="outline" :loading="publishing" @click="publishProfile">
                          {{ $t('settings.profile.publish') }}
                        </AppButton>
                        <span v-if="message" class="text-xs text-emerald-600 dark:text-emerald-400">{{ message }}</span>
                        <span v-if="publishMessage" class="text-xs text-emerald-600 dark:text-emerald-400">{{ publishMessage }}</span>
                      </div>
                    </div>
                  </div>

                  <div v-if="identity">
                    <h4 class="settings-group-title">{{ $t('settings.account.title') }}</h4>
                    <details>
                      <summary class="cursor-pointer text-xs text-muted-foreground">{{ $t('common.advanced.toggle') }}</summary>
                      <div class="space-y-3 mt-3">
                        <div class="settings-row-stack">
                          <div class="flex items-center justify-between">
                            <p class="text-xs text-muted-foreground">{{ $t('settings.account.stakeAddress') }}</p>
                            <button class="settings-copy-btn pressable" @click="copyText(identity.stake_address)">{{ $t('common.actions.copy') }}</button>
                          </div>
                          <code class="settings-code">{{ identity.stake_address }}</code>
                        </div>

                        <div class="settings-row-stack">
                          <div class="flex items-center justify-between">
                            <p class="text-xs text-muted-foreground">{{ $t('settings.account.paymentAddress') }}</p>
                            <button class="settings-copy-btn pressable" @click="copyText(identity.payment_address)">{{ $t('common.actions.copy') }}</button>
                          </div>
                          <code class="settings-code">{{ identity.payment_address }}</code>
                        </div>

                        <div class="settings-row-stack">
                          <div class="flex items-center justify-between">
                            <p class="text-xs text-muted-foreground">{{ $t('settings.account.deviceId') }}</p>
                            <button
                              v-if="p2pStatus?.peer_id"
                              class="settings-copy-btn pressable"
                              @click="copyText(p2pStatus.peer_id)"
                            >
                              {{ $t('common.actions.copy') }}
                            </button>
                          </div>
                          <code v-if="p2pStatus?.peer_id" class="settings-code">{{ p2pStatus.peer_id }}</code>
                          <p v-else class="text-xs text-muted-foreground italic">{{ $t('settings.account.offline') }}</p>
                        </div>

                        <div v-if="identity.profile_hash" class="settings-row-stack">
                          <div class="flex items-center justify-between">
                            <p class="text-xs text-muted-foreground">{{ $t('settings.account.profileFingerprint') }}</p>
                            <button class="settings-copy-btn pressable" @click="copyText(identity.profile_hash)">{{ $t('common.actions.copy') }}</button>
                          </div>
                          <code class="settings-code">{{ identity.profile_hash }}</code>
                        </div>
                      </div>
                    </details>
                  </div>
                </template>

                <!-- ──────────── Security & Privacy ──────────── -->
                <template v-else-if="activeSection === 'security'">
                  <div>
                    <h4 class="settings-group-title">{{ $t('settings.security.accountTitle') }}</h4>
                    <div class="divide-y divide-border/50 rounded-lg border border-border">
                      <div class="settings-action-row flex items-center justify-between gap-4 p-4">
                        <div>
                          <p class="text-sm font-medium text-foreground">{{ $t('settings.security.recoveryPhrase') }}</p>
                          <p class="text-xs text-muted-foreground">{{ $t('settings.security.recoveryPhraseDesc') }}</p>
                        </div>
                        <AppButton variant="outline" size="sm" @click="openExportModal">
                          {{ $t('settings.security.export') }}
                        </AppButton>
                      </div>
                      <div class="settings-action-row flex items-center justify-between gap-4 p-4">
                        <div>
                          <p class="text-sm font-medium text-foreground">{{ $t('settings.security.lockTitle') }}</p>
                          <p class="text-xs text-muted-foreground">{{ $t('settings.security.lockDesc') }}</p>
                        </div>
                        <AppButton variant="outline" size="sm" :loading="locking" @click="lockWallet">
                          {{ $t('settings.security.lock') }}
                        </AppButton>
                      </div>
                    </div>
                  </div>

                  <div v-if="profiles.length === 1 && !activeProfile?.local_child">
                    <h4 class="settings-group-title">{{ $t('settings.security.deviceTitle') }}</h4>
                    <div class="rounded-lg border border-border p-4">
                      <div class="settings-action-row flex items-center justify-between gap-4">
                        <div>
                          <p class="text-sm font-medium text-foreground">{{ $t('settings.security.biometricTitle') }}</p>
                          <p class="text-xs text-muted-foreground">{{ $t('settings.security.biometricDesc') }}</p>
                        </div>
                        <AppButton
                          v-if="biometricEnabled"
                          variant="outline"
                          size="sm"
                          :loading="biometricBusy"
                          @click="disableBiometric"
                        >
                          {{ $t('settings.security.disable') }}
                        </AppButton>
                      </div>

                      <div v-if="!biometricAvailable" class="mt-3 text-xs text-muted-foreground">
                        {{ $t('settings.security.biometricUnavailable') }}
                      </div>

                      <div v-else-if="!biometricEnabled" class="mt-3 flex flex-col sm:flex-row sm:items-end gap-2">
                        <div class="flex-1">
                          <AppInput
                            v-model="biometricPassword"
                            :label="$t('settings.security.passwordLabel')"
                            type="password"
                            :placeholder="$t('settings.security.passwordPlaceholder')"
                          />
                        </div>
                        <AppButton size="sm" :loading="biometricBusy" @click="enableBiometric">
                          {{ $t('settings.security.enable') }}
                        </AppButton>
                      </div>

                      <div v-else class="mt-3 text-xs text-emerald-600 dark:text-emerald-400">
                        {{ $t('settings.security.biometricEnabled') }}
                      </div>

                      <p v-if="biometricMessage" class="mt-2 text-xs text-muted-foreground">
                        {{ biometricMessage }}
                      </p>
                      <p v-if="biometricDiagnostics" class="mt-1 text-xs text-muted-foreground/80">
                        {{ biometricDiagnostics }}
                      </p>
                    </div>
                  </div>

                  <div data-settings-group="privacy" class="scroll-mt-4 space-y-6">
                    <h4 class="settings-group-title">{{ $t('settings.security.privacyTitle') }}</h4>
                    <div data-settings-group="presence" class="scroll-mt-4">
                      <PresenceSettings :variant="presenceMine?.supervised ? 'child' : 'self'" />
                    </div>
                    <PrivacyDisclosurePanel />
                    <div data-settings-group="search-history" class="scroll-mt-4">
                      <SearchHistoryPrivacy />
                    </div>
                  </div>
                </template>

                <!-- ──────────── Personalization ──────────── -->
                <template v-else-if="activeSection === 'personalization'">
                  <AppearancePanel data-settings-group="appearance" class="scroll-mt-4" />

                  <div data-settings-group="language" class="scroll-mt-4">
                    <h4 class="settings-group-title">{{ t('common.language.label') }}</h4>
                    <LanguageSelector />
                  </div>

                  <NavigationPersonalizationPanel />

                  <div data-settings-group="dashboard" class="scroll-mt-4">
                    <WidgetConfigPanel />
                  </div>

                  <WorkspacesPanel />

                  <div data-settings-group="learning" class="scroll-mt-4 space-y-3">
                    <h4 class="settings-group-title">{{ t('learn.personalization.modalTitle') }}</h4>
                    <div class="rounded-xl border border-border bg-card p-4 flex flex-wrap items-center justify-between gap-3">
                      <div class="min-w-0">
                        <p class="text-sm font-medium text-foreground">{{ t('learn.planner.title') }}</p>
                        <p class="text-xs text-muted-foreground mt-0.5">{{ t('learn.planner.subtitle') }}</p>
                      </div>
                      <div class="flex flex-wrap items-center gap-2">
                        <ReaderFocusControls :is-text-lesson="true" />
                        <AppButton
                          variant="outline"
                          size="sm"
                          data-testid="settings-open-notebook"
                          @click="router.push('/learning/notebook')"
                        >
                          {{ t('learn.notebook.title') }}
                        </AppButton>
                      </div>
                    </div>
                  </div>

                  <div data-settings-group="input" class="scroll-mt-4">
                    <KeyboardGesturesSettingsPanel />
                  </div>
                </template>

                <!-- ──────────── System ──────────── -->
                <template v-else-if="activeSection === 'system'">
                  <UpdatePanel />
                  <div data-settings-group="notifications" class="scroll-mt-4">
                    <NotificationsPanel />
                  </div>
                  <SearchPackSetting />

                  <div data-settings-group="sync-backup" class="scroll-mt-4">
                    <h4 class="settings-group-title">{{ $t('dashboard.sync.title') }}</h4>
                    <div class="rounded-lg border border-border p-4 flex flex-wrap items-center justify-between gap-3">
                      <p class="text-sm text-muted-foreground">{{ $t('dashboard.sync.subtitle') }}</p>
                      <div class="flex flex-wrap items-center gap-2">
                        <AppButton
                          variant="outline"
                          size="sm"
                          data-testid="settings-open-sync"
                          @click="router.push('/sync')"
                        >
                          {{ $t('dashboard.sync.title') }}
                        </AppButton>
                      </div>
                    </div>
                  </div>

                  <div>
                    <h4 class="settings-group-title">{{ $t('settings.storage.title') }}</h4>
                    <div v-if="storageStats" class="space-y-5 rounded-lg border border-border p-4">
                      <div>
                        <div class="flex items-center justify-between mb-1.5">
                          <p class="text-sm font-medium text-foreground">{{ $t('settings.storage.cacheLabel') }}</p>
                          <p class="text-xs text-muted-foreground">
                            {{ formatBytes(storageStats.total_pinned_bytes) }}
                            <template v-if="storageStats.quota_bytes > 0">
                              {{ $t('settings.storage.cacheOf', { size: formatBytes(storageStats.quota_bytes) }) }}
                            </template>
                            <template v-else>
                              {{ $t('settings.storage.unlimited') }}
                            </template>
                          </p>
                        </div>
                        <div class="h-2 rounded-full bg-muted/50 overflow-hidden">
                          <div
                            class="h-full rounded-full transition-all duration-(--duration-slow)"
                            :class="usageColor(storageStats.usage_percent)"
                            :style="{ width: storageStats.usage_percent !== null ? `${Math.min(storageStats.usage_percent, 100)}%` : '0%' }"
                          />
                        </div>
                        <p class="mt-1 text-xs text-muted-foreground">
                          {{ $t('settings.storage.cached', { count: storageStats.pin_count }, storageStats.pin_count) }}
                          <template v-if="storageStats.evictable_bytes > 0">
                            &middot; {{ $t('settings.storage.canBeFreed', { size: formatBytes(storageStats.evictable_bytes) }) }}
                          </template>
                        </p>
                      </div>

                      <div>
                        <p class="text-sm font-medium text-foreground mb-2">{{ $t('settings.storage.quotaLabel') }}</p>
                        <div class="flex flex-wrap gap-2">
                          <button
                            v-for="option in QUOTA_OPTIONS"
                            :key="option.bytes"
                            class="px-3 py-1.5 text-xs font-medium rounded-lg border transition-colors"
                            :class="quotaBytes === option.bytes
                              ? 'bg-primary text-primary-foreground border-primary'
                              : 'bg-background text-foreground border-border hover:bg-muted/50'"
                            @click="setQuota(option.bytes)"
                          >
                            {{ option.bytes === 0 ? $t('settings.storage.unlimitedOption') : option.label }}
                          </button>
                        </div>
                      </div>

                      <div class="flex flex-wrap items-center gap-3">
                        <AppButton
                          variant="outline"
                          size="sm"
                          :loading="evicting"
                          :disabled="storageStats.evictable_bytes === 0"
                          @click="freeSpace"
                        >
                          {{ $t('settings.storage.freeSpace') }}
                        </AppButton>
                        <span v-if="storageMessage" class="text-xs text-muted-foreground">{{ storageMessage }}</span>
                      </div>
                    </div>
                    <div v-else class="rounded-lg border border-border p-4 text-sm text-muted-foreground">
                      {{ $t('settings.storage.loading') }}
                    </div>
                  </div>

                  <div>
                    <h4 class="settings-group-title">{{ $t('settings.network.title') }}</h4>
                    <div class="rounded-lg border border-border p-4">
                      <div class="settings-action-row flex items-center justify-between gap-4">
                        <div>
                          <p class="text-sm font-medium text-foreground">{{ $t('settings.network.nodeLabel') }}</p>
                          <p class="text-xs text-muted-foreground">
                            <template v-if="p2pStatus?.is_running">
                              {{ $t('common.status.connected') }} · {{ $t('settings.network.deviceIdLabel') }}
                              <code class="font-mono text-[11px]">{{ p2pStatus.peer_id?.slice(0, 12) }}…</code>
                            </template>
                            <template v-else-if="p2pStatus">
                              {{ $t('common.status.offline') }}
                            </template>
                            <template v-else>
                              {{ $t('settings.network.starting') }}
                            </template>
                          </p>
                        </div>
                        <AppButton variant="outline" size="sm" @click="gotoNetwork">
                          {{ $t('settings.network.openNetwork') }}
                        </AppButton>
                      </div>
                    </div>

                    <div class="mt-3">
                      <RelayManager />
                    </div>
                  </div>
                </template>

                <!-- ──────────── Plugins ──────────── -->
                <template v-else-if="activeSection === 'plugins'">
                  <PluginSettingsView v-if="activePluginCid" :key="activePluginCid" :cid="activePluginCid" @changed="loadPluginIndex" />
                  <template v-else>
                    <PluginsPanel />
                    <div data-settings-group="automation" class="scroll-mt-4 border-t border-border/60 pt-6">
                      <AutomationPanel />
                    </div>
                  </template>
                </template>

                <!-- ──────────── Guardian (oversight transparency) ──────────── -->
                <template v-else-if="activeSection === 'guardian'">
                  <RouterLink class="block text-primary underline" to="/safety/contacts">{{ $t('guardian.safety.contacts') }}</RouterLink>
                  <GuardianPanel />
                </template>

                <!-- ──────────── Integrity — monitored sessions + kept evidence ──────────── -->
                <template v-else-if="activeSection === 'integrity'">
                  <IntegrityHistorySection />
                </template>

                <!-- ──────────── Organisations — requests and who has access ──────────── -->
                <template v-else-if="activeSection === 'organisations'">
                  <OrganisationsSettings :cloud-settings-section="developerEnabled ? 'developer' : 'advanced'" />
                </template>

                <!-- ──────────── Assistant access — external MCP clients ──────────── -->
                <template v-else-if="activeSection === 'assistants'">
                  <AssistantAccessPanel />
                </template>

                <template v-else-if="activeSection === 'developer' && developerEnabled">
                  <CloudOriginField class="mt-5" />
                  <div v-if="localDecisionsOnly.value !== null" class="shrink-0 rounded-xl border border-border bg-card p-4">
                    <div class="flex items-center justify-between gap-4">
                      <div>
                        <p class="text-sm font-medium text-foreground">{{ t('settings.developer.localDecisions') }}</p>
                        <p id="local-decisions-help" class="mt-1 text-xs text-muted-foreground">{{ t('settings.developer.localDecisionsHelp') }}</p>
                      </div>
                      <AppSwitch
                        :model-value="localDecisionsOnly.value"
                        :label="t('settings.developer.localDecisions')"
                        aria-describedby="local-decisions-help"
                        :disabled="savingDecisionSetting"
                        @update:model-value="setLocalDecisionsOnly"
                      />
                    </div>
                    <p v-if="decisionSettingError" role="alert" class="mt-2 text-xs text-destructive">{{ decisionSettingError }}</p>
                  </div>
                  <DeveloperSeedsPanel />
                </template>

                <!-- ──────────── Advanced — every registered setting ──────────── -->
                <template v-else-if="activeSection === 'advanced'">
                  <PersonhoodLabPanel />
                  <!-- Release builds have no Developer section; the Cloud address
                       lives here instead, where Organisations points. -->
                  <CloudOriginField v-if="!developerEnabled" />
                  <AdvancedSettingsPanel
                    @open-section="(id) => { if (isSettingsSectionId(id)) setSection(id) }"
                  />
                  <div class="rounded-xl border border-error/30 bg-error/5 p-4 space-y-3">
                    <div>
                      <h4 class="text-sm font-semibold text-error">{{ $t('settings.advanced.deleteVault.title') }}</h4>
                      <p class="mt-1 text-xs text-muted-foreground">
                        {{ $t('settings.advanced.deleteVault.description') }}
                      </p>
                    </div>
                    <AppButton variant="danger" size="sm" @click="openDeleteVaultModal">
                      {{ $t('settings.advanced.deleteVault.button') }}
                    </AppButton>
                  </div>
                </template>
              </div>
            </section>

        <!-- Export Recovery Phrase modal -->
        <AppModal
          :open="showExportModal"
          :title="$t('settings.export.title')"
          max-width="28rem"
          @close="closeExportModal"
        >
          <div v-if="!exportedMnemonic && !exportConfirmed">
            <AppAlert variant="error" class="mb-4">
              {{ $t('settings.export.warning') }}
            </AppAlert>
            <div class="flex gap-2">
              <AppButton variant="ghost" class="flex-1" @click="closeExportModal">{{ $t('common.actions.cancel') }}</AppButton>
              <AppButton variant="danger" class="flex-1" @click="confirmExport">
                {{ $t('settings.export.understand') }}
              </AppButton>
            </div>
          </div>

          <div v-else-if="exportConfirmed && !exportedMnemonic && !exporting && !exportError">
            <p class="text-sm text-muted-foreground mb-3">{{ $t('settings.export.enterPassword') }}</p>
            <AppInput
              v-model="exportPassword"
              type="password"
              :placeholder="$t('settings.export.passwordPlaceholder')"
              class="mb-3"
              @keyup.enter="doExport"
            />
            <div class="flex gap-2">
              <AppButton variant="ghost" class="flex-1" @click="closeExportModal">{{ $t('common.actions.cancel') }}</AppButton>
              <AppButton
                variant="danger"
                class="flex-1"
                :disabled="!exportPassword"
                @click="doExport"
              >
                {{ $t('settings.export.showPhrase') }}
              </AppButton>
            </div>
          </div>

          <div v-else-if="exporting" class="text-center py-4">
            <div data-progress aria-hidden="true" class="w-6 h-6 border-2 border-primary border-t-transparent rounded-full animate-spin mx-auto mb-2" />
            <p class="text-sm text-muted-foreground">{{ $t('settings.export.decrypting') }}</p>
          </div>

          <div v-else-if="exportError">
            <AppAlert variant="error" class="mb-3">{{ exportError }}</AppAlert>
            <div class="flex gap-2">
              <AppButton variant="outline" class="flex-1" @click="closeExportModal">{{ $t('common.actions.close') }}</AppButton>
              <AppButton variant="ghost" class="flex-1" @click="exportError = ''">{{ $t('settings.export.tryAgain') }}</AppButton>
            </div>
          </div>

          <div v-else-if="exportedMnemonic">
            <div class="grid grid-cols-2 sm:grid-cols-3 gap-2 mb-4">
              <div
                v-for="(word, i) in exportedMnemonic.split(' ')"
                :key="i"
                class="flex items-center gap-2 text-sm py-1.5 px-2.5 rounded bg-muted/30"
              >
                <span class="text-xs text-muted-foreground w-5 text-end">{{ i + 1 }}.</span>
                <span class="font-mono font-medium">{{ word }}</span>
              </div>
            </div>
            <AppButton class="w-full" @click="closeExportModal">{{ $t('common.actions.done') }}</AppButton>
          </div>
        </AppModal>

        <!-- Delete Vault confirmation modal (Settings → Advanced) -->
        <AppModal
          :open="showDeleteVaultModal"
          :title="$t('settings.advanced.deleteVault.modalTitle')"
          max-width="26rem"
          @close="closeDeleteVaultModal"
        >
          <div class="space-y-4">
            <AppAlert variant="error">
              {{ $t('settings.advanced.deleteVault.warning') }}
            </AppAlert>
            <p class="text-sm text-muted-foreground">
              {{
                activeProfile?.unlock_mode === 'age_appropriate_pin'
                  ? $t('settings.advanced.deleteVault.enterPin')
                  : $t('settings.advanced.deleteVault.enterPassword')
              }}
            </p>
            <form class="space-y-3" @submit.prevent="confirmDeleteVault">
              <AppInput
                v-model="deleteVaultPassword"
                type="password"
                :label="activeProfile?.unlock_mode === 'age_appropriate_pin' ? $t('profile.family.pin') : $t('onboarding.password.passwordLabel')"
                :inputmode="activeProfile?.unlock_mode === 'age_appropriate_pin' ? 'numeric' : undefined"
                :error="deleteVaultError"
                :disabled="deletingVault"
              />
              <div class="flex gap-2">
                <AppButton
                  type="button"
                  variant="ghost"
                  class="flex-1"
                  :disabled="deletingVault"
                  @click="closeDeleteVaultModal"
                >
                  {{ $t('common.actions.cancel') }}
                </AppButton>
                <AppButton
                  type="submit"
                  variant="danger"
                  class="flex-1"
                  :loading="deletingVault"
                  :disabled="deletingVault || deleteVaultPassword.length === 0"
                >
                  {{ $t('settings.advanced.deleteVault.confirm') }}
                </AppButton>
              </div>
            </form>
          </div>
        </AppModal>
  </div>
</template>

<style scoped>
.settings-page {
  height: 100%;
  min-height: 0;
}

.settings-sidebar { flex-shrink: 0; }
.settings-sidebar h2:focus, .settings-section-header h3:focus { box-shadow: none; }
.settings-body { overscroll-behavior: contain; overflow-wrap: anywhere; }
.settings-body--developer { display: flex; flex-direction: column; overflow: hidden; padding-block: 0; }
@media (max-width: 767px) { .settings-body--developer { display: block; overflow-y: auto; } }
.settings-nav-item:focus-visible { outline: 2px solid var(--app-primary); outline-offset: -2px; }


.settings-nav-item {
  display: flex;
  align-items: center;
  gap: 0.625rem;
  width: 100%;
  padding: 0.75rem;
  min-height: 3.25rem;
  border-radius: 0.5rem;
  color: var(--app-foreground);
  background: transparent;
  border: none;
  cursor: pointer;
  text-align: start;
  flex-shrink: 0;
  --selection-background: color-mix(in srgb, var(--app-primary) 10%, transparent);
}

/* The item's content holds no controls of its own. WebKit drops :active (and
   with it the press feedback) when the press lands on a clipped, truncated
   descendant, so presses land on the item itself. */
.settings-nav-item > * { pointer-events: none; }

.settings-nav-item:hover {
  background: color-mix(in srgb, var(--app-muted) 50%, transparent);
}

.settings-nav-item--active {
  color: var(--app-primary-ink);
}

.settings-nav-item--active .settings-nav-icon {
  color: var(--app-primary-ink);
}

.settings-plugin-thumb {
  overflow: hidden;
  border-radius: 0.375rem;
  color: #fff;
  font-size: 0.75rem;
  font-weight: 700;
}

/* Matched-setting chips sit under the plugin result, aligned with its text. */
.settings-plugin-matches { padding-inline-start: 2.875rem; }
.settings-setting-chip:focus-visible { outline: 2px solid var(--app-primary); outline-offset: 1px; }

.settings-nav-icon {
  display: inline-flex;
  flex-shrink: 0;
  width: 1.5rem;
  height: 1.5rem;
  align-items: center;
  justify-content: center;
  color: var(--app-muted-foreground);
}

.settings-group-title {
  font-size: 0.75rem;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.05em;
  color: var(--app-muted-foreground);
  margin-bottom: 0.75rem;
}

.settings-row-stack {
  padding: 0.75rem;
  border-radius: 0.5rem;
  border: 1px solid var(--app-border);
  background: color-mix(in srgb, var(--app-muted) 15%, transparent);
}

.settings-code {
  display: block;
  margin-top: 0.375rem;
  font-family: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;
  font-size: 0.6875rem;
  word-break: break-all;
  user-select: all;
  color: var(--app-foreground);
}

.settings-copy-btn {
  font-size: 0.6875rem;
  color: var(--app-muted-foreground);
  background: transparent;
  border: none;
  padding: 0.125rem 0.375rem;
  border-radius: 0.25rem;
  cursor: pointer;
}

.settings-copy-btn:hover {
  color: var(--app-foreground);
  background: color-mix(in srgb, var(--app-muted) 50%, transparent);
}

/* Theme picker cards */
.theme-card {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 0.5rem;
  padding: 0.75rem;
  border-radius: 0.5rem;
  border: 1px solid var(--app-border);
  background: var(--app-background);
  color: var(--app-foreground);
  cursor: pointer;
}

.theme-card:hover {
  background: color-mix(in srgb, var(--app-muted) 30%, transparent);
}

.theme-card--active {
  border-color: var(--app-primary);
  background: color-mix(in srgb, var(--app-primary) 8%, transparent);
}

.theme-card-swatch {
  width: 100%;
  height: 2.5rem;
  border-radius: 0.375rem;
  border: 1px solid var(--app-border);
}

.theme-card-swatch--light {
  background: linear-gradient(135deg, #ffffff 50%, #f3f4f6 50%);
}

.theme-card-swatch--dark {
  background: linear-gradient(135deg, #0b0b0e 50%, #1f1f25 50%);
}

.theme-card-swatch--system {
  background: linear-gradient(135deg, #ffffff 50%, #0b0b0e 50%);
}

.vis-option {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 0.25rem;
  align-items: flex-start;
  padding: 0.6rem 0.8rem;
  border-radius: 0.6rem;
  border: 1px solid var(--app-border);
  background: var(--app-card);
  font-size: 0.8rem;
  font-weight: 600;
  color: var(--app-foreground);
  text-align: start;
}
.vis-option--active {
  border-color: var(--app-primary);
  background: color-mix(in srgb, var(--app-primary) 7%, var(--app-card));
}
.vis-desc {
  font-size: 0.68rem;
  font-weight: 400;
  color: var(--app-muted-foreground);
}
@media (max-width: 767px) {
  .settings-sidebar { flex: 1; width: 100%; }
  .settings-content, .settings-page--detail .settings-sidebar { display: none; }
  .settings-page--detail .settings-content { display: flex; }
  .settings-nav-item { padding: 1rem 0.75rem; border-bottom: 1px solid var(--app-border); border-radius: 0; }
  .settings-nav-icon { width: 2.5rem; height: 2.5rem; border-radius: 0.75rem; background: var(--app-muted); }
  .settings-plugin-matches { padding-inline-start: 3.875rem; padding-block: 0.5rem; border-bottom: 1px solid var(--app-border); }
  .settings-setting-chip { min-height: 32px; font-size: 0.75rem; }
  .settings-body :deep(.btn), .settings-body :deep(summary), .settings-copy-btn { min-height: 44px; }
  .settings-body :deep(.btn) { white-space: normal; }
  .settings-body :deep(input:not([type="checkbox"]):not([type="radio"]):not([type="range"])),
  .settings-body :deep(textarea), .settings-body :deep(select) { font-size: 16px; min-height: 44px; }
  .settings-body :deep(input[type="checkbox"]) { width: 20px; height: 20px; flex-shrink: 0; }
  .settings-action-row { flex-wrap: wrap; }
  .settings-action-row > div { flex: 1 1 12rem; }
}

</style>

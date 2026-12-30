<script setup lang="ts">
import PresenceDot from '@/components/ui/PresenceDot.vue'
import { usePresence } from '@/composables/usePresence'
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter, useRoute } from 'vue-router'
import { windowDragRegion } from '@/utils/windowDragRegion'

import { getVersion } from '@tauri-apps/api/app'
import { AppBadge } from '@/components/ui'
import ProfileAvatar from '@/components/profile/ProfileAvatar.vue'
import ShortcutsHelpModal from '@/components/layout/ShortcutsHelpModal.vue'
import ModeSwitcher from '@/components/layout/ModeSwitcher.vue'
import WorkspaceMenu from '@/components/workspaces/WorkspaceMenu.vue'
import { useMode } from '@/composables/useMode'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { useTheme } from '@/composables/useTheme'
import { useP2P } from '@/composables/useP2P'
import { useProfiles } from '@/composables/useProfiles'
import { usePlatform } from '@/composables/usePlatform'
import { useOmniSearch } from '@/composables/useOmniSearch'
import { useKeyboardShortcuts, formatCombo } from '@/composables/useKeyboardShortcuts'
import { useDiagnostics } from '@/composables/useDiagnostics'
import { useNotifications } from '@/composables/useNotifications'
import { useChat } from '@/composables/useChat'
import { useChatAvailability } from '@/composables/useChatAvailability'
import { useChatEntry } from '@/composables/useDisplayChoices'
import { CANDIDATE_INTERVIEWS_PATH } from '@/utils/candidateInterviews'

import { usePhoneShell } from '@/composables/usePhoneLayout'
import { usePhoneTopBar } from '@/composables/usePhoneTopBar'
import { useNavigationLayout } from '@/composables/useNavigationLayout'
import { routeBacks, routeTitles } from '@/layouts/phoneNavigation'

const { t } = useI18n()
defineProps<{ sidebarCollapsed: boolean }>()
const emit = defineEmits<{ toggleSidebar: []; tour: [] }>()

const router = useRouter()
const route = useRoute()
const { mobileTabs, topBarPinned } = useNavigationLayout()
const tab = computed(() =>
  mobileTabs.value.find((item) => route.path.replace(/\/$/, '') === item.path.split('?')[0]),
)
// Home is the app's root in every mode, even when a mode's tab bar leaves it out.
const atRoot = computed(() => !!tab.value || route.path === '/home')
const phone = usePhoneShell()
const phonePage = usePhoneTopBar()
const phoneHeading = ref<HTMLElement | null>(null)
const phoneTitle = computed(() => {
  const label = tab.value?.labelKey ?? routeTitles[String(route.name)] ?? 'common.app.name'
  return phonePage.value?.title ?? t(label)
})
function phoneBack() {
  if (phonePage.value?.back) return phonePage.value.back()
  const backTo = phonePage.value?.backTo ?? routeBacks[String(route.name)]?.(route)
  const pathOf = (url: unknown) => String(url ?? '').split('?')[0]
  if (canGoBack.value && (!backTo || pathOf(window.history.state?.back) === pathOf(backTo))) router.back()
  else void router.replace(backTo ?? '/home')
}
// When a page moves its section heading here, move keyboard focus with it.
watch(() => route.path, () => {
  if (phonePage.value) phoneHeading.value?.focus({ preventScroll: true })
}, { flush: 'post' })

// The four learner roots have their own headings. Keep Back and the page
// title on drill-downs and on roots that delegate their title to this bar.
const workspaceHeader = computed(() => isMobilePlatform && phone.value && atRoot.value &&
  !phonePage.value && !isInstructorMode.value && !isGuardianMode.value &&
  ['/home', '/learn', '/live', '/more'].includes(route.path.replace(/\/$/, '')))

const { theme, setTheme } = useTheme()
const { status: p2pStatus, startPolling } = useP2P()
const { displayName, lockProfile, activeProfile } = useProfiles()
const { isInstructorMode, isGuardianMode, toggleMode, canSwitchModes } = useMode()
const { refreshAccountStatus } = useAccountStatus()
const { isMobilePlatform, isMac, platform } = usePlatform()
const omniSearch = useOmniSearch()
const { shortcuts, registerAction } = useKeyboardShortcuts()
const shortcutsHelpOpen = ref(false)
const diagnostics = useDiagnostics()
const { unread: unreadNotifications } = useNotifications()
const bellLabel = computed(() =>
  unreadNotifications.value > 0
    ? t('notifications.bellUnread', { count: unreadNotifications.value })
    : t('notifications.bell'),
)
const chat = useChat()
const { restricted: chatRestricted } = useChatAvailability()
const chatEntry = useChatEntry()

function openOmniSearch() {
  omniSearch.open()
}

function openSettings() {
  void router.push('/settings')
}

// Register centralized shortcut actions. The global keydown listener in
// useKeyboardShortcuts dispatches to these — no per-component listener
// needed.
registerAction('settings', () => {
  openSettings()
})
registerAction('nav-back', () => router.back())
registerAction('nav-forward', () => router.forward())
registerAction('toggle-sidebar', () => emit('toggleSidebar'))
// Toggle rather than open: pressing the same combo again should close the
// sheet, which is what every other help overlay does.
registerAction('shortcuts-help', () => {
  shortcutsHelpOpen.value = !shortcutsHelpOpen.value
})
const canGoBack = ref(false)
const canGoForward = ref(false)

function syncNavButtons() {
  if (typeof window === 'undefined') return
  const state = (window.history.state ?? {}) as { back?: string | null; forward?: string | null }
  canGoBack.value = Boolean(state.back)
  canGoForward.value = Boolean(state.forward)
}

onMounted(() => {
  startPolling(15000)
  window.addEventListener('popstate', syncNavButtons)
  syncNavButtons()
})

onUnmounted(() => {
  window.removeEventListener('popstate', syncNavButtons)
})

// --- Theme toggle dropdown ---
const themeOptions = computed(() => [
  { value: 'light' as const, label: t('nav.theme.light'), icon: 'M12 3v1m0 16v1m9-9h-1M4 12H3m15.364 6.364l-.707-.707M6.343 6.343l-.707-.707m12.728 0l-.707.707M6.343 17.657l-.707.707M16 12a4 4 0 11-8 0 4 4 0 018 0z' },
  { value: 'dark' as const, label: t('nav.theme.dark'), icon: 'M20.354 15.354A9 9 0 018.646 3.646 9.003 9.003 0 0012 21a9.003 9.003 0 008.354-5.646z' },
  { value: 'system' as const, label: t('nav.theme.system'), icon: 'M9.75 17L9 20l-1 1h8l-1-1-.75-3M3 13h18M5 17h14a2 2 0 002-2V5a2 2 0 00-2-2H5a2 2 0 00-2 2v10a2 2 0 002 2z' },
])
const themeMenuOpen = ref(false)
const themeMenuRef = ref<HTMLElement | null>(null)

function selectTheme(t: 'light' | 'dark' | 'system') {
  setTheme(t)
  themeMenuOpen.value = false
}

function onClickOutsideTheme(e: MouseEvent) {
  if (themeMenuRef.value && !themeMenuRef.value.contains(e.target as Node)) {
    themeMenuOpen.value = false
  }
}

onMounted(() => document.addEventListener('click', onClickOutsideTheme))
onUnmounted(() => document.removeEventListener('click', onClickOutsideTheme))

// --- User menu dropdown ---
const userMenuOpen = ref(false)
const userMenuRef = ref<HTMLElement | null>(null)
const userMenuButton = ref<HTMLButtonElement | null>(null)
// Less frequent actions fold under More tools, closed again on every open.
const moreToolsOpen = ref(false)

function onClickOutsideUser(e: MouseEvent) {
  if (userMenuRef.value && !userMenuRef.value.contains(e.target as Node)) {
    userMenuOpen.value = false
  }
}

function onUserMenuKeydown(e: KeyboardEvent) {
  if (e.key !== 'Escape' || !userMenuOpen.value) return
  userMenuOpen.value = false
  userMenuButton.value?.focus()
}

watch(userMenuOpen, open => {
  if (!open) return
  moreToolsOpen.value = false
  void refreshAccountStatus()
})
// Close dropdown on route change
watch(() => route.path, () => { userMenuOpen.value = false })
watch(() => route.fullPath, () => { syncNavButtons() })

onMounted(() => {
  document.addEventListener('click', onClickOutsideUser)
  document.addEventListener('keydown', onUserMenuKeydown)
})
onUnmounted(() => {
  document.removeEventListener('click', onClickOutsideUser)
  document.removeEventListener('keydown', onUserMenuKeydown)
})

function navigateFromMenu(path: string) {
  userMenuOpen.value = false
  router.push(path)
}

function requestDiagnostics(): void {
  userMenuOpen.value = false
  void diagnostics.requestEntry().catch(e => console.warn('diagnostics entry failed:', e))
}

const switching = ref(false)

async function handleSwitchProfile() {
  // In-flight guard: without it the button gives no feedback during the
  // multi-second teardown, so repeat clicks (and the keyboard shortcut) fire
  // concurrent `lock_profile` calls that race each other.
  if (switching.value) return
  switching.value = true
  userMenuOpen.value = false
  // The root lock screen hides private content immediately and keeps the
  // picker unavailable until cleanup succeeds, including after a failure.
  try {
    await lockProfile()
    await router.replace('/profiles')
  } catch (e) {
    console.warn('lock failed:', e)
  } finally {
    switching.value = false
  }
}

registerAction('switch-profile', () => {
  handleSwitchProfile()
})

registerAction('toggle-mode', () => {
  if (canSwitchModes.value) void toggleMode()
})

// Pre-release marker. Label is a static stage flag; the exact version is
// surfaced in the tooltip, fetched from Tauri at runtime (no-op on web).
const appVersion = ref('')
const alphaTitle = computed(() =>
  appVersion.value
    ? t('nav.prerelease.titleVersion', { version: appVersion.value })
    : t('nav.prerelease.title'),
)
onMounted(async () => {
  try { appVersion.value = await getVersion() } catch { /* non-tauri context */ }
})

const avatarBg = computed(() => activeProfile.value?.color ?? '#4f46e5')
const activeAvatar = computed(
  () => activeProfile.value?.avatar ?? { kind: 'folio' as const, value: { seed: activeProfile.value?.id || displayName.value || 'alexandria' } },
)

const presence = usePresence()
const ownDot = computed(() => {
  const reach = presence.mine.value?.reach
  return reach && reach !== 'nobody' ? { kind: 'open' as const, label: t('settings.presence.you') } : null
})
</script>

<template>
  <header
    class="topbar"
    :class="{ 'topbar--phone': phone, 'topbar--macos': isMac, 'topbar--windows': platform === 'windows' }"
    v-bind="windowDragRegion"
  >
    <!-- Left: Sidebar toggle -->
    <div v-show="!workspaceHeader" class="topbar-left">
      <!-- Sidebar toggle (desktop only) -->
      <button
        v-if="!isMobilePlatform"
        class="topbar-icon-btn desktop-control"
        :aria-label="sidebarCollapsed ? $t('nav.topbar.expandSidebar') : $t('nav.topbar.collapseSidebar')"
        :title="sidebarCollapsed ? $t('nav.topbar.expandSidebar') : $t('nav.topbar.collapseSidebar')"
        @click="emit('toggleSidebar')"
      >
        <svg class="h-[1.125rem] w-[1.125rem]" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75">
          <rect x="3" y="3" width="18" height="18" rx="3" stroke-linecap="round" stroke-linejoin="round" />
          <path d="M9 3v18" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
      </button>

      <button
        class="topbar-icon-btn desktop-control"
        :class="{ 'topbar-icon-btn--disabled': !canGoBack }"
        :disabled="!canGoBack"
        :aria-disabled="!canGoBack"
        :aria-label="$t('nav.topbar.goBack')"
        :title="$t('common.actions.back')"
        @click="router.back()"
      >
        <svg class="h-[1.05rem] w-[1.05rem] rtl:-scale-x-100" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
          <path stroke-linecap="round" stroke-linejoin="round" d="M15 19l-7-7 7-7" />
        </svg>
      </button>

      <button
        class="topbar-icon-btn desktop-control"
        :class="{ 'topbar-icon-btn--disabled': !canGoForward }"
        :disabled="!canGoForward"
        :aria-disabled="!canGoForward"
        :aria-label="$t('nav.topbar.goForward')"
        :title="$t('nav.topbar.forward')"
        @click="router.forward()"
      >
        <svg class="h-[1.05rem] w-[1.05rem] rtl:-scale-x-100" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
          <path stroke-linecap="round" stroke-linejoin="round" d="M9 5l7 7-7 7" />
        </svg>
      </button>

      <AppBadge variant="warning" class="topbar-alpha-badge desktop-control" :title="alphaTitle">{{ $t('nav.topbar.alpha') }}</AppBadge>

      <button
        v-if="!atRoot"
        class="topbar-icon-btn phone-control"
        :aria-label="$t('nav.topbar.goBack')"
        :title="$t('common.actions.back')"
        @click="phoneBack()"
      >
        <svg class="h-[1.05rem] w-[1.05rem] rtl:-scale-x-100" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
          <path stroke-linecap="round" stroke-linejoin="round" d="M15 19l-7-7 7-7" />
        </svg>
      </button>
      <h1
        ref="phoneHeading"
        tabindex="-1"
        class="phone-title truncate font-semibold"
        :class="{ 'phone-title--root': atRoot }"
        :title="phoneTitle"
      >{{ phoneTitle }}</h1>

      <!-- Unmissable surface indicator: which hat is the user wearing? -->
      <AppBadge
        v-if="isInstructorMode"
        variant="governance"
        class="topbar-mode-badge"
        :title="$t('nav.topbar.instructorModeHint')"
      >
        <span class="hidden md:inline">{{ $t('nav.topbar.instructorMode') }}</span>
        <span class="md:hidden">{{ $t('nav.mode.instructor') }}</span>
      </AppBadge>
      <AppBadge
        v-else-if="isGuardianMode"
        class="topbar-mode-badge topbar-mode-badge--guardian"
        :title="$t('nav.topbar.guardianHint')"
      >
        {{ $t('nav.topbar.guardian') }}
      </AppBadge>
    </div>

    <!-- Which private workspace filters courses, goals and classes, on every page -->
    <WorkspaceMenu :phone="phone" :expanded="workspaceHeader" />

    <!-- Center: Omni-search trigger -->
    <!-- On a tab's root page with chat inside search, the page's own field replaces this on phones. -->
    <div class="topbar-search-wrapper" :class="{ 'topbar-search-wrapper--phone-field': chatEntry === 'search' && tab }">
      <button
        type="button"
        class="topbar-search topbar-search--button"
        :aria-label="$t('nav.topbar.openSearch')"
        @click="openOmniSearch"
      >
        <svg class="topbar-search-icon" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
          <path stroke-linecap="round" stroke-linejoin="round" d="M21 21l-6-6m2-5a7 7 0 11-14 0 7 7 0 0114 0z" />
        </svg>
        <span class="topbar-search-placeholder">{{ $t('nav.topbar.searchPlaceholder') }}</span>
        <kbd class="topbar-search-kbd">{{ shortcuts.search ? formatCombo(shortcuts.search.keys) : '' }}</kbd>
      </button>
    </div>

    <!-- Right: pinned shortcuts + mode switch + P2P + theme + avatar -->
    <div class="topbar-right">
      <div v-if="topBarPinned.length > 0" class="hidden lg:flex items-center gap-1" data-testid="topbar-pinned">
        <button
          v-for="pin in topBarPinned"
          :key="pin.id"
          type="button"
          class="pressable inline-flex items-center gap-1 rounded-md border border-border/70 bg-card/80 px-2 py-1 text-xs font-medium text-foreground hover:border-primary/50 hover:text-primary"
          :class="route.path === pin.path.split('?')[0] ? 'border-primary/60 text-primary-text bg-primary/5' : ''"
          :title="t(pin.labelKey)"
          @click="router.push(pin.path)"
        >
          <span class="max-w-24 truncate">{{ t(pin.mobileLabelKey ?? pin.labelKey) }}</span>
        </button>
      </div>

      <!-- Learner ⇄ Instructor switch (instructor accounts only).
           The utility sits on a plain wrapper: the component's own scoped
           `.mode-switcher[data-v-…] { display: flex }` outranks `hidden`, so on
           the component itself the class did nothing and the bar overflowed a
           phone-width window. -->
      <div class="hidden md:flex" data-tour="mode-switch">
        <ModeSwitcher />
      </div>

      <!-- Connection status — hidden on mobile -->
      <div class="hidden md:flex items-center gap-1.5 text-xs text-muted-foreground">
        <span
          class="w-2 h-2 rounded-full"
          :class="p2pStatus?.is_running
            ? 'bg-success'
            : p2pStatus != null ? 'bg-muted-foreground/40' : 'bg-warning animate-pulse'"
        />
        <span class="topbar-connection-label">{{ p2pStatus?.is_running ? t('common.status.connected') : p2pStatus != null ? t('network.offline') : t('network.starting') }}</span>
      </div>

      <!-- Help and safety. Phones reach it from the profile menu. -->
      <button
        class="topbar-icon-btn desktop-control"
        :aria-label="$t('nav.userMenu.helpSafety')"
        :title="$t('nav.userMenu.helpSafety')"
        data-testid="topbar-help"
        @click="router.push('/safety/help')"
      >
        <svg class="w-[1.125rem] h-[1.125rem]" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" aria-hidden="true">
          <circle cx="12" cy="12" r="9" /><path d="M9.5 9.2a2.6 2.6 0 0 1 5 .9c0 1.7-2.5 2.2-2.5 3.9M12 17h.01" />
        </svg>
      </button>
      <!-- Notifications bell: the inbox, with the unread count -->
      <button
        class="topbar-icon-btn topbar-bell relative"
        :aria-label="bellLabel"
        :title="bellLabel"
        @click="router.push('/notifications')"
      >
        <svg class="w-[1.125rem] h-[1.125rem]" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
          <path stroke-linecap="round" stroke-linejoin="round" d="M15 17h5l-1.405-1.405A2.032 2.032 0 0118 14.158V11a6.002 6.002 0 00-4-5.659V5a2 2 0 10-4 0v.341C7.67 6.165 6 8.388 6 11v3.159c0 .538-.214 1.055-.595 1.436L4 17h5m6 0v1a3 3 0 11-6 0v-1m6 0H9" />
        </svg>
        <span v-if="unreadNotifications > 0" class="topbar-bell-count" aria-hidden="true">
          {{ unreadNotifications > 99 ? '99+' : unreadNotifications }}
        </span>
      </button>
      <!-- Global chat. Disabled, not hidden, during assessments so the
           learner can see where it went. Narrow windows use a floating button. -->
      <div v-if="chatEntry !== 'hidden'" class="hidden md:flex">
      <button
        class="topbar-icon-btn"
        :class="{ 'topbar-icon-btn--active': chat.panelOpen.value && !chatRestricted, 'topbar-icon-btn--disabled': chatRestricted }"
        :disabled="chatRestricted"
        :aria-pressed="chat.panelOpen.value && !chatRestricted"
        :aria-label="chatRestricted ? t('chat.paused') : t('chat.panel.title')"
        data-testid="topbar-chat"
        :title="chatRestricted ? t('chat.paused') : `${t('chat.panel.shortcut')} ${shortcuts['toggle-chat'] ? formatCombo(shortcuts['toggle-chat'].keys) : ''}`"
        @click="chat.toggle()"
      >
        <svg class="h-[1.125rem] w-[1.125rem]" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round">
          <path d="M4 5h16v11H8l-4 4z" />
          <path stroke-linecap="round" d="M8 10h8M8 13h5" />
        </svg>
      </button>
      </div>

      <!-- Theme toggle dropdown -->
      <div ref="themeMenuRef" class="desktop-control relative">
        <button
          class="topbar-icon-btn"
          aria-haspopup="listbox"
          :aria-expanded="themeMenuOpen"
          :aria-label="$t('nav.theme.ariaLabel', { theme })"
          @click.stop="themeMenuOpen = !themeMenuOpen"
        >
          <svg class="w-[1.125rem] h-[1.125rem]" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
            <path v-if="theme === 'dark'" stroke-linecap="round" stroke-linejoin="round" d="M20.354 15.354A9 9 0 018.646 3.646 9.003 9.003 0 0012 21a9.003 9.003 0 008.354-5.646z" />
            <path v-else-if="theme === 'light'" stroke-linecap="round" stroke-linejoin="round" d="M12 3v1m0 16v1m9-9h-1M4 12H3m15.364 6.364l-.707-.707M6.343 6.343l-.707-.707m12.728 0l-.707.707M6.343 17.657l-.707.707M16 12a4 4 0 11-8 0 4 4 0 018 0z" />
            <path v-else stroke-linecap="round" stroke-linejoin="round" d="M9.75 17L9 20l-1 1h8l-1-1-.75-3M3 13h18M5 17h14a2 2 0 002-2V5a2 2 0 00-2-2H5a2 2 0 00-2 2v10a2 2 0 002 2z" />
          </svg>
        </button>

        <Transition
          enter-active-class="transition duration-(--duration-fast) ease-out"
          enter-from-class="transform scale-95 opacity-0"
          enter-to-class="transform scale-100 opacity-100"
          leave-active-class="transition duration-(--duration-fast) ease-in"
          leave-from-class="transform scale-100 opacity-100"
          leave-to-class="transform scale-95 opacity-0"
        >
          <div v-if="themeMenuOpen" data-tauri-drag-region="false" class="absolute end-0 mt-2 w-36 origin-top-right rounded-lg border border-border bg-card shadow-lg z-50">
            <div class="p-1">
              <button
                v-for="opt in themeOptions"
                :key="opt.value"
                class="flex items-center gap-2 w-full px-3 py-2 text-sm rounded-md transition-colors text-start"
                :class="theme === opt.value
                  ? 'bg-primary/10 text-primary-text font-medium'
                  : 'text-foreground hover:bg-muted'"
                role="option"
                :aria-selected="theme === opt.value"
                @click="selectTheme(opt.value)"
              >
                <svg class="w-4 h-4 shrink-0" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                  <path stroke-linecap="round" stroke-linejoin="round" :d="opt.icon" />
                </svg>
                {{ opt.label }}
              </button>
            </div>
          </div>
        </Transition>
      </div>

      <!-- User avatar with dropdown -->
      <div ref="userMenuRef" class="user-menu relative">
        <button
          ref="userMenuButton"
          class="user-avatar-btn relative flex h-8 w-8 items-center justify-center rounded-full"
          :class="isInstructorMode ? 'user-avatar-btn--instructor' : isGuardianMode ? 'user-avatar-btn--guardian' : ''"
          :aria-label="$t('nav.userMenu.ariaLabel', { name: displayName || $t('nav.userMenu.defaultName') })"
          data-tour="profile-menu"
          aria-haspopup="true"
          :aria-expanded="userMenuOpen"
          @click.stop="userMenuOpen = !userMenuOpen"
        >
          <span class="relative inline-flex shrink-0">
            <ProfileAvatar
              :avatar="activeAvatar"
              :fallback-name="displayName || ''"
              :color="avatarBg"
              :seed="activeProfile?.id || displayName || ''"
              :size="32"
            />
            <!-- Your own dot, while anyone can see it -->
            <PresenceDot v-if="ownDot" :state="ownDot" size="sm" style="--presence-ring: var(--app-background)" data-testid="own-presence-dot" />
          </span>
        </button>

        <Transition
          enter-active-class="transition duration-(--duration-fast) ease-out"
          enter-from-class="transform scale-95 opacity-0"
          enter-to-class="transform scale-100 opacity-100"
          leave-active-class="transition duration-(--duration-fast) ease-in"
          leave-from-class="transform scale-100 opacity-100"
          leave-to-class="transform scale-95 opacity-0"
        >
          <div
            v-if="userMenuOpen"
            id="account-menu"
            data-tauri-drag-region="false"
            data-testid="account-menu"
            class="account-dropdown absolute end-0 mt-2 origin-top-right rounded-xl border border-border bg-card p-1.5 shadow-lg z-50"
          >
            <!-- Identity: opens My Profile -->
            <button class="account-row account-identity" data-testid="menu-profile" @click="navigateFromMenu('/profile')">
              <!-- The bar's avatar already announces the presence dot. -->
              <span class="relative inline-flex shrink-0" aria-hidden="true">
                <ProfileAvatar
                  :avatar="activeAvatar"
                  :fallback-name="displayName || ''"
                  :color="avatarBg"
                  :seed="activeProfile?.id || displayName || ''"
                  :size="40"
                />
                <PresenceDot v-if="ownDot" :state="ownDot" size="sm" style="--presence-ring: var(--app-card)" />
              </span>
              <span class="min-w-0 flex-1">
                <span class="block truncate text-[0.9375rem] font-semibold text-foreground">{{ displayName || $t('nav.userMenu.anonymous') }}</span>
                <span class="block truncate text-xs text-muted-foreground">{{ $t('nav.userMenu.myProfile') }}</span>
              </span>
              <svg class="account-chevron rtl:-scale-x-100" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
                <path d="m9 6 6 6-6 6" />
              </svg>
            </button>
            <div v-if="canSwitchModes" class="account-modes flex justify-center md:hidden" @click="userMenuOpen = false">
              <ModeSwitcher />
            </div>

            <div class="account-divider" role="separator" />

            <button class="account-row" @click="navigateFromMenu('/activity-log')">
              <svg class="account-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M3 12a9 9 0 1 1 3 7M3 5v7h6M12 7v5l4 2" /></svg>
              <span class="account-label">{{ $t('nav.userMenu.activityLog') }}</span>
            </button>
            <button class="account-row" @click="userMenuOpen = false; openSettings()">
              <svg class="account-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M4 6h5m4 0h7M4 12h10m4 0h2M4 18h2m4 0h10M13 6a2 2 0 1 1-4 0 2 2 0 1 1 4 0M18 12a2 2 0 1 1-4 0 2 2 0 1 1 4 0M10 18a2 2 0 1 1-4 0 2 2 0 1 1 4 0" /></svg>
              <span class="account-label">{{ $t('nav.userMenu.settings') }}</span>
            </button>
            <!-- Help and safety (also the top bar's ? on wider windows) -->
            <button class="account-row" data-testid="menu-help" @click="navigateFromMenu('/safety/help')">
              <svg class="account-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 2l9 4v6q-1 6-9 10-8-4-9-10V6zM9 12l2 2 4-5" /></svg>
              <span class="account-label">{{ $t('nav.userMenu.helpSafety') }}</span>
            </button>
            <button
              class="account-row"
              :aria-expanded="moreToolsOpen"
              aria-controls="account-more-tools"
              data-testid="menu-more-tools"
              @click="moreToolsOpen = !moreToolsOpen"
            >
              <svg class="account-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M3 4h7v7H3zM14 4h7v7h-7zM3 15h7v6H3zM14 15h7v6h-7z" /></svg>
              <span class="account-label">{{ $t('nav.userMenu.moreTools') }}</span>
              <span class="account-fold" aria-hidden="true">{{ moreToolsOpen ? '−' : '+' }}</span>
            </button>
            <div v-show="moreToolsOpen" id="account-more-tools" class="account-more">
              <!-- Interviews: the candidate's invitations, interviews, offers and panel seats -->
              <button class="account-row" @click="navigateFromMenu(CANDIDATE_INTERVIEWS_PATH)">
                <svg class="account-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M3 5h13v14H3zM16 10l6-4v12l-6-4" /></svg>
                <span class="account-label">{{ $t('nav.userMenu.interviews') }}</span>
              </button>
              <button class="account-row" @click="navigateFromMenu('/reputation')">
                <svg class="account-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 2l3 7h7l-6 5 2 7-6-4-6 4 2-7-6-5h7z" /></svg>
                <span class="account-label">{{ $t('nav.userMenu.myReputation') }}</span>
              </button>
              <button class="account-row" @click="navigateFromMenu('/sponsor')">
                <svg class="account-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 20 4.2 12.4a4.6 4.6 0 0 1 0-6.5 4.6 4.6 0 0 1 6.5 0L12 7.2l1.3-1.3a4.6 4.6 0 0 1 6.5 6.5z" /></svg>
                <span class="account-label">{{ $t('nav.userMenu.sponsor') }}</span>
              </button>
              <button class="account-row" @click="navigateFromMenu('/dashboard/sentinel')">
                <svg class="account-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M2 12s3.6-7 10-7 10 7 10 7-3.6 7-10 7S2 12 2 12M15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0" /></svg>
                <span class="account-label">{{ $t('nav.userMenu.sentinel') }}</span>
              </button>
              <button v-if="activeProfile && !activeProfile.local_child" class="account-row" @click="userMenuOpen = false; emit('tour')">
                <svg class="account-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><circle cx="12" cy="12" r="9" /><path d="m16 8-2.5 5.5L8 16l2.5-5.5Z" /></svg>
                <span class="account-label">{{ $t('common.tour.title') }}</span>
              </button>
              <button
                class="account-row"
                :class="{ 'account-row--active': diagnostics.enabled.value }"
                data-testid="menu-diagnostics"
                @click="requestDiagnostics"
              >
                <svg class="account-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M9.75 3.75h4.5m-6 0h7.5l-.75 4.5 3.75 7.5A3 3 0 0 1 16.07 20.25H7.93a3 3 0 0 1-2.68-4.5L9 8.25l-.75-4.5z" /></svg>
                <span class="account-label">{{ diagnostics.enabled.value ? $t('common.diagnostics.active') : $t('common.diagnostics.enter') }}</span>
                <span v-if="diagnostics.enabled.value" class="account-live-dot" aria-hidden="true" />
              </button>
            </div>

            <!-- Phones: theme and Forward, which the bar has no room for -->
            <div class="md:hidden">
              <div class="account-divider" role="separator" />
              <div class="account-footer">
                <div class="account-theme" role="group" :aria-label="$t('nav.theme.label')" data-testid="menu-theme">
                  <button
                    v-for="opt in themeOptions"
                    :key="opt.value"
                    class="account-theme-btn"
                    :aria-label="opt.label"
                    :title="opt.label"
                    :aria-pressed="theme === opt.value"
                    @click="setTheme(opt.value)"
                  >
                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path :d="opt.icon" /></svg>
                  </button>
                </div>
                <button
                  class="account-theme-btn account-forward"
                  :aria-label="$t('nav.topbar.goForward')"
                  :title="$t('nav.topbar.forward')"
                  :disabled="!canGoForward"
                  @click="router.forward()"
                >
                  <svg class="rtl:-scale-x-100" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M4 12h16m-6-6 6 6-6 6" /></svg>
                </button>
              </div>
            </div>

            <div class="account-divider" role="separator" />
            <button class="account-row" :disabled="switching" data-testid="menu-lock-switch" @click="handleSwitchProfile">
              <svg class="account-icon" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M5 10h14v11H5zM8 10V7a4 4 0 0 1 8 0v3M12 14v3" /></svg>
              <span class="account-label">{{ $t('nav.userMenu.lockSwitchUser') }}</span>
              <kbd v-if="!isMobilePlatform && shortcuts['switch-profile']" class="account-kbd">{{ formatCombo(shortcuts['switch-profile'].keys) }}</kbd>
            </button>
          </div>
        </Transition>
      </div>
    </div>
  </header>

  <ShortcutsHelpModal :open="shortcutsHelpOpen" @close="shortcutsHelpOpen = false" />
</template>

<style scoped>
/* =========================================
   Topbar Layout
   ========================================= */

.topbar {
  display: flex;
  align-items: center;
  height: 3rem;
  padding: 0 0.75rem;
  border-bottom: 1px solid var(--app-border);
  background: var(--app-background);
  gap: 0.5rem;
  flex-shrink: 0;
}

.topbar--macos {
  /* Physical, NOT logical: reserves space for the macOS traffic-light window
     controls, which stay top-left even in RTL. Do not switch to padding-inline-start. */
  padding-left: 5rem;
}

.topbar-left {
  display: flex;
  align-items: center;
  gap: 0;
  flex-shrink: 0;
}

.topbar-alpha-badge {
  margin-inline-start: 0.5rem;
  padding: 0.0625rem 0.4375rem;
  font-size: 0.6875rem;
  letter-spacing: 0.02em;
  text-transform: uppercase;
  cursor: default;
}

.topbar-mode-badge {
  margin-inline-start: 0.375rem;
  padding: 0.0625rem 0.4375rem;
  font-size: 0.6875rem;
  letter-spacing: 0.02em;
  text-transform: uppercase;
  cursor: default;
  white-space: nowrap;
}

.topbar-mode-badge--guardian {
  background: color-mix(in srgb, var(--mode-guardian-accent) 15%, transparent);
  color: var(--mode-guardian-accent);
}

.topbar-right {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  flex-shrink: 0;
}

/* Icon buttons (sidebar toggle, app icon) */
.topbar-bell-count {
  position: absolute;
  top: 0.1rem;
  inset-inline-end: 0.15rem;
  min-width: 1rem;
  height: 1rem;
  padding: 0 0.25rem;
  border-radius: 9999px;
  background: var(--app-error);
  color: var(--app-error-foreground);
  font-size: 0.6rem;
  font-weight: 700;
  line-height: 1rem;
  text-align: center;
  pointer-events: none;
}

.topbar-icon-btn.topbar-icon-btn--active {
  color: var(--app-primary-ink);
  background: color-mix(in srgb, var(--app-primary) 12%, transparent);
}

.topbar-icon-btn {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 2.25rem;
  height: 2rem;
  border-radius: 0.5rem;
  color: var(--app-muted-foreground);
  background: transparent;
  border: none;
  cursor: pointer;
  transition: color var(--duration-fast), background var(--duration-fast);
}

.topbar-icon-btn:hover {
  color: var(--app-foreground);
  background: color-mix(in srgb, var(--app-muted) 50%, transparent);
}

.topbar-icon-btn--disabled,
.topbar-icon-btn:disabled {
  opacity: 0.42;
  cursor: default;
}

/* =========================================
   Account menu
   ========================================= */

.account-dropdown {
  width: 18.25rem;
  max-width: calc(100vw - 16px);
  /* Short and landscape windows scroll the menu instead of clipping it. */
  max-height: calc(100dvh - 3.5rem - var(--sat, env(safe-area-inset-top)) - var(--sab, env(safe-area-inset-bottom)));
  overflow-y: auto;
  overscroll-behavior: contain;
}

.account-row {
  display: flex;
  align-items: center;
  gap: 0.75rem;
  width: 100%;
  min-height: 2.25rem;
  padding: 0.375rem 0.625rem;
  border-radius: 0.625rem;
  font-size: 0.875rem;
  line-height: 1.3;
  text-align: start;
  color: var(--app-foreground);
  transition: background var(--duration-fast), color var(--duration-fast);
}

.account-row:hover:not(:disabled) {
  background: color-mix(in srgb, var(--app-muted) 70%, transparent);
}

.account-row:disabled {
  opacity: 0.5;
  cursor: default;
}

.account-row:focus-visible,
.account-theme-btn:focus-visible {
  outline: 2px solid var(--app-primary);
  outline-offset: -2px;
}

.account-identity {
  gap: 0.75rem;
  padding-block: 0.5rem;
}

.account-chevron {
  width: 1.125rem;
  height: 1.125rem;
  flex-shrink: 0;
  color: var(--app-muted-foreground);
}

.account-icon {
  width: 1.1875rem;
  height: 1.1875rem;
  flex-shrink: 0;
  color: var(--app-primary-ink);
}

/* Long translations wrap rather than vanish behind an ellipsis. */
.account-label {
  flex: 1;
  min-width: 0;
  overflow-wrap: anywhere;
}

.account-fold {
  flex-shrink: 0;
  width: 1.25rem;
  font-size: 1.125rem;
  line-height: 1;
  text-align: center;
  color: var(--app-muted-foreground);
}

.account-more {
  margin-top: 0.125rem;
  border-radius: 0.625rem;
  background: color-mix(in srgb, var(--app-muted) 30%, transparent);
}

.account-row--active,
.account-row--active .account-label {
  color: var(--app-primary-ink);
  font-weight: 500;
}

.account-live-dot {
  width: 0.5rem;
  height: 0.5rem;
  flex-shrink: 0;
  border-radius: 9999px;
  background: var(--app-primary);
}

.account-kbd {
  flex-shrink: 0;
  font-family: inherit;
  font-size: 0.75rem;
  color: var(--app-muted-foreground);
}

.account-divider {
  margin: 0.375rem 0.375rem;
  border-top: 1px solid var(--app-border);
}

.account-modes {
  padding: 0.375rem 0.25rem 0.125rem;
}

.account-footer {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 0.5rem;
}

.account-theme {
  display: inline-flex;
  gap: 0.1875rem;
  padding: 0.1875rem;
  border-radius: 0.75rem;
  background: color-mix(in srgb, var(--app-muted) 55%, transparent);
}

.account-theme-btn {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 44px;
  height: 44px;
  flex-shrink: 0;
  border-radius: 0.625rem;
  color: var(--app-muted-foreground);
  transition: background var(--duration-fast), color var(--duration-fast);
}

.account-theme-btn > svg {
  width: 1.1875rem;
  height: 1.1875rem;
}

.account-theme-btn:hover:not(:disabled) {
  color: var(--app-foreground);
}

.account-theme-btn[aria-pressed='true'] {
  color: var(--app-primary-ink);
  background: color-mix(in srgb, var(--app-primary) 14%, var(--app-card));
  box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--app-primary) 30%, transparent);
}

.account-forward:disabled {
  opacity: 0.42;
  cursor: default;
}

/* =========================================
   Topbar Omni-search
   ========================================= */

.topbar-search-wrapper {
  flex: 1 1 0%;
  display: flex;
  justify-content: center;
  min-width: 0;
  padding: 0 0.25rem;
}

.topbar-search {
  position: relative;
  display: flex;
  align-items: center;
  width: 100%;
  max-width: 32rem;
  background: color-mix(in srgb, var(--app-muted) 35%, transparent);
  border: 1px solid transparent;
  border-radius: 0.5rem;
  transition:
    background var(--duration-base),
    border-color var(--duration-base),
    box-shadow var(--duration-base);
}

.topbar-search:hover {
  background: color-mix(in srgb, var(--app-muted) 55%, transparent);
}

.topbar-search--focused {
  background: var(--app-card);
  border-color: color-mix(in srgb, var(--app-primary) 40%, transparent);
  box-shadow: 0 0 0 3px color-mix(in srgb, var(--app-primary) 8%, transparent);
}

.topbar-search--focused:hover {
  background: var(--app-card);
}

.topbar-search-icon {
  position: absolute;
  inset-inline-start: 0.625rem;
  width: 0.875rem;
  height: 0.875rem;
  color: color-mix(in srgb, var(--app-muted-foreground) 50%, transparent);
  pointer-events: none;
  flex-shrink: 0;
}

.topbar-search-input {
  width: 100%;
  padding: 0.375rem 2rem 0.375rem 2rem;
  font-size: 1rem;       /* 16px on mobile — prevents iOS Safari auto-zoom on focus */
  line-height: 1.5;
  color: var(--app-foreground);
  background: transparent;
  border: none;
  outline: none;
}

@media (min-width: 640px) {
  .topbar-search-input {
    font-size: 0.8125rem; /* Restore compact size on desktop */
  }
}

.topbar-search-input::placeholder {
  color: color-mix(in srgb, var(--app-muted-foreground) 50%, transparent);
}

.topbar-search-clear {
  position: absolute;
  inset-inline-end: 0.375rem;
  display: flex;
  align-items: center;
  justify-content: center;
  width: 1.25rem;
  height: 1.25rem;
  border-radius: 0.25rem;
  color: color-mix(in srgb, var(--app-muted-foreground) 60%, transparent);
  transition: color var(--duration-fast), background var(--duration-fast);
  cursor: pointer;
  background: transparent;
  border: none;
}

.topbar-search-clear:hover {
  color: var(--app-foreground);
  background: color-mix(in srgb, var(--app-muted) 50%, transparent);
}

.topbar-search-kbd {
  position: absolute;
  inset-inline-end: 0.5rem;
  display: flex;
  align-items: center;
  justify-content: center;
  min-width: 1.25rem;
  height: 1.25rem;
  padding: 0 0.375rem;
  font-size: 0.625rem;
  font-weight: 500;
  font-family: inherit;
  color: color-mix(in srgb, var(--app-muted-foreground) 45%, transparent);
  background: color-mix(in srgb, var(--app-muted) 50%, transparent);
  border: 1px solid color-mix(in srgb, var(--app-border) 40%, transparent);
  border-radius: 0.25rem;
  pointer-events: none;
}

/* Button-style trigger (opens omni search palette) */
.topbar-search--button {
  cursor: pointer;
  text-align: start;
  font: inherit;
  color: inherit;
  padding: 0;
}

.topbar-search-placeholder {
  flex: 1;
  display: block;
  color: color-mix(in srgb, var(--app-muted-foreground) 55%, transparent);
  padding: 0.375rem 3.5rem 0.375rem 2rem;
  font-size: 1rem;
  line-height: 1.5;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  pointer-events: none; /* let clicks pass through to the button */
}

@media (min-width: 640px) {
  .topbar-search-placeholder {
    font-size: 0.8125rem;
  }
}

.phone-control, .phone-title { display: none; }

/* The shell's phone layout (usePhoneShell), including a rotated phone. */
.topbar--phone { min-height: max(48px, 3rem); height: auto; padding-inline: 4px 10px; gap: 0; }
.topbar--phone.topbar--macos { padding-left: 80px; }
.topbar--phone .topbar-left { flex: 1; min-width: 0; }
.topbar--phone .phone-title {
  display: block;
  flex: 1;
  padding-inline: 0 4px;
  font-family: var(--font-display);
  font-size: 1.125rem;
  letter-spacing: var(--display-tracking, -0.01em);
  line-height: var(--display-leading, 1.35);
}
.topbar--phone .phone-title--root { padding-inline-start: 12px; font-size: 1.3125rem; }
/* Phones give the title the full row; the avatar ring and the menu's
   role switch show which mode is active. */
.topbar--phone .topbar-mode-badge { display: none; }
.topbar--phone .user-avatar-btn--instructor .profile-avatar {
  box-shadow: 0 0 0 2px var(--app-background), 0 0 0 4px var(--app-governance);
}
.topbar--phone .user-avatar-btn--guardian .profile-avatar {
  box-shadow: 0 0 0 2px var(--app-background), 0 0 0 4px var(--mode-guardian-accent);
}
.topbar--phone .topbar-right { gap: 0; }
.topbar--phone .desktop-control, .topbar--phone .topbar-search-placeholder, .topbar--phone .topbar-search-kbd { display: none; }
.topbar--phone .phone-control { display: flex; }
.topbar--phone .account-dropdown { width: min(20.625rem, calc(100vw - 16px)); }
.topbar--phone .account-row { min-height: 44px; }
/* Shortcuts are a desktop affordance; touch layouts drop the hint. */
.topbar--phone .account-kbd { display: none; }
.topbar--phone .topbar-search-wrapper { flex: none; padding: 0; }
.topbar--phone .topbar-icon-btn, .topbar--phone .topbar-search, .topbar--phone .user-menu > button {
  width: 44px;
  min-height: 44px;
  height: auto;
  flex-shrink: 0;
}
.topbar--phone .topbar-search-wrapper .topbar-search { justify-content: center; background: transparent; }
.topbar--phone .topbar-search-wrapper--phone-field { display: none; }
.topbar--phone .topbar-search-icon { position: static; color: var(--app-muted-foreground); }
.topbar--phone .topbar-search-icon, .topbar--phone .topbar-bell > svg, .topbar--phone .phone-control > svg { width: 20px; height: 20px; }
.topbar--phone .topbar-bell-count { top: 4px; }

/* Narrow desktop window: the mode switcher already names the mode, and the
   bottom bar the connection, so search keeps its room. */
@media (48rem <= width < 64rem) {
  .topbar-mode-badge, .topbar-search-kbd { display: none; }
  .topbar-connection-label { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  .topbar-search-placeholder { padding-inline-end: 0.625rem; }
}
/* Too narrow for a readable prompt: search is its icon. */
@media (48rem <= width < 56rem) {
  .topbar-search { min-width: 2.125rem; min-height: 2rem; }
  .topbar-search-placeholder { display: none; }
}

/* Dark mode search overrides */
:is(.dark *) .topbar-search {
  background: color-mix(in srgb, white 5%, transparent);
}

:is(.dark *) .topbar-search:hover {
  background: color-mix(in srgb, white 8%, transparent);
}

:is(.dark *) .topbar-search--focused {
  background: var(--app-card);
  box-shadow: 0 0 0 3px color-mix(in srgb, var(--app-primary) 15%, transparent);
}

:is(.dark *) .topbar-search--focused:hover {
  background: var(--app-card);
}
</style>

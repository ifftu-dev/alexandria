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

import { usePhoneTopBar } from '@/composables/usePhoneTopBar'
import { useNavigationLayout } from '@/composables/useNavigationLayout'
import { routeTitles } from '@/layouts/phoneNavigation'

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
const phonePage = usePhoneTopBar()
const phoneHeading = ref<HTMLElement | null>(null)
const phoneTitle = computed(() => {
  const label = tab.value?.labelKey ?? routeTitles[String(route.name)] ?? 'common.app.name'
  return phonePage.value?.title ?? t(label)
})
function phoneBack() {
  const backTo = phonePage.value?.backTo
  if (canGoBack.value && (!backTo || window.history.state?.back === backTo)) router.back()
  else void router.replace(backTo ?? '/home')
}
// When a page moves its section heading here, move keyboard focus with it.
watch(() => route.path, () => {
  if (phonePage.value) phoneHeading.value?.focus({ preventScroll: true })
}, { flush: 'post' })

const { theme, setTheme } = useTheme()
const { status: p2pStatus, startPolling } = useP2P()
const { displayName, lockProfile, activeProfile } = useProfiles()
const { isInstructorMode, isGuardianMode, toggleMode, canSwitchModes } = useMode()
const { isInstructor, isParent, refreshAccountStatus } = useAccountStatus()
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

function onClickOutsideUser(e: MouseEvent) {
  if (userMenuRef.value && !userMenuRef.value.contains(e.target as Node)) {
    userMenuOpen.value = false
  }
}

// Close dropdown on route change
watch(userMenuOpen, open => { if (open) void refreshAccountStatus() })
watch(() => route.path, () => { userMenuOpen.value = false })
watch(() => route.fullPath, () => { syncNavButtons() })

onMounted(() => document.addEventListener('click', onClickOutsideUser))
onUnmounted(() => document.removeEventListener('click', onClickOutsideUser))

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
    :class="{ 'topbar--macos': isMac, 'topbar--windows': platform === 'windows' }"
    v-bind="windowDragRegion"
  >
    <!-- Left: Sidebar toggle -->
    <div class="topbar-left">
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
        {{ p2pStatus?.is_running ? t('common.status.connected') : p2pStatus != null ? t('network.offline') : t('network.starting') }}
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
          class="relative flex h-8 w-8 items-center justify-center rounded-full"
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
          <div v-if="userMenuOpen" data-tauri-drag-region="false" class="account-dropdown absolute end-0 mt-2 w-60 origin-top-right rounded-xl border border-border bg-card shadow-lg z-50">
            <div v-if="canSwitchModes" class="flex justify-center border-b border-border px-3 py-2.5 md:hidden" @click="userMenuOpen = false">
              <ModeSwitcher />
            </div>
            <!-- User info header -->
            <div class="border-b border-border px-4 py-3">
              <!-- Wraps the role badge under the name rather than squeezing
                   both: "Instructor · Learner Mode" left the name as "uipass…". -->
              <div class="flex flex-wrap items-center gap-x-1.5 gap-y-1">
                <p class="min-w-0 max-w-full truncate text-sm font-medium text-foreground">
                  {{ displayName || $t('nav.userMenu.anonymous') }}
                </p>
                <span
                  class="inline-block whitespace-nowrap rounded-full px-1.5 py-0.5 text-[10px] font-medium capitalize leading-none"
                  :class="isInstructorMode ? 'bg-governance/15 text-governance' : 'bg-muted text-muted-foreground'"
                >
                  {{ isInstructor ? (isInstructorMode ? $t('nav.userMenu.roleInstructor') : $t('nav.userMenu.roleInstructorLearner')) : isInstructorMode ? $t('instructor.workspace.staff') : isParent ? $t('onboarding.roles.parentTitle') : $t('nav.mode.learner') }}
                </span>
                <span
                  v-if="isParent && isInstructor"
                  class="topbar-mode-badge--guardian inline-block whitespace-nowrap rounded-full px-1.5 py-0.5 text-[10px] font-medium leading-none"
                >
                  {{ $t('nav.topbar.guardian') }}
                </span>
              </div>
              <p class="truncate text-xs text-muted-foreground mt-0.5">
                {{ $t('nav.userMenu.onThisDevice') }}
              </p>
            </div>

            <!-- Navigation links -->
            <div class="p-1">
              <div class="md:hidden">
                <div class="flex items-center justify-between gap-2 px-3">
                  <AppBadge variant="warning" :title="alphaTitle">{{ $t('nav.topbar.alpha') }}</AppBadge>
                  <select v-model="theme" :aria-label="$t('nav.theme.ariaLabel', { theme })" class="min-h-11 rounded-md bg-card px-2 text-sm">
                    <option v-for="opt in themeOptions" :key="opt.value" :value="opt.value">{{ opt.label }}</option>
                  </select>
                </div>
                <button
                  class="w-full rounded-lg px-3 py-2 text-start text-sm hover:bg-muted disabled:opacity-40"
                  :aria-label="$t('nav.topbar.goForward')"
                  :disabled="!canGoForward"
                  @click="router.forward()"
                >{{ $t('nav.topbar.forward') }}</button>
              </div>
              <!-- My Profile -->
              <button class="flex items-center gap-2 rounded-lg px-3 py-2 w-full text-sm text-foreground transition-colors hover:bg-muted" @click="navigateFromMenu('/profile')">
                <svg class="h-4 w-4 text-muted-foreground" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M15.75 6a3.75 3.75 0 11-7.5 0 3.75 3.75 0 017.5 0zM4.501 20.118a7.5 7.5 0 0114.998 0A17.933 17.933 0 0112 21.75c-2.676 0-5.216-.584-7.499-1.632z" />
                </svg>
                {{ $t('nav.userMenu.myProfile') }}
              </button>
              <!-- Interviews: the candidate's invitations, interviews, offers and panel seats -->
              <button class="flex min-h-11 items-center gap-2 rounded-lg px-3 py-2 w-full text-sm text-foreground transition-colors hover:bg-muted sm:min-h-0" @click="navigateFromMenu(CANDIDATE_INTERVIEWS_PATH)">
                <svg class="h-4 w-4 text-muted-foreground" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M8 7V3m8 4V3m-9 8h10M5 21h14a2 2 0 002-2V7a2 2 0 00-2-2H5a2 2 0 00-2 2v12a2 2 0 002 2z" />
                </svg>
                {{ $t('nav.userMenu.interviews') }}
              </button>
              <!-- Sponsor -->
              <button class="flex items-center gap-2 rounded-lg px-3 py-2 w-full text-sm text-foreground transition-colors hover:bg-muted" @click="navigateFromMenu('/sponsor')">
                <svg class="h-4 w-4 text-muted-foreground" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M3 21v-2a4 4 0 014-4h10a4 4 0 014 4v2M7 7a4 4 0 108 0 4 4 0 00-8 0z" />
                </svg>
                {{ $t('nav.userMenu.sponsor') }}
              </button>

              <!-- My Reputation -->
              <button class="flex items-center gap-2 rounded-lg px-3 py-2 w-full text-sm text-foreground transition-colors hover:bg-muted" @click="navigateFromMenu('/reputation')">
                <svg class="h-4 w-4 text-muted-foreground" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M11.049 2.927c.3-.921 1.603-.921 1.902 0l1.519 4.674a1 1 0 00.95.69h4.915c.969 0 1.371 1.24.588 1.81l-3.976 2.888a1 1 0 00-.363 1.118l1.518 4.674c.3.922-.755 1.688-1.538 1.118l-3.976-2.888a1 1 0 00-1.176 0l-3.976 2.888c-.783.57-1.838-.197-1.538-1.118l1.518-4.674a1 1 0 00-.363-1.118l-3.976-2.888c-.784-.57-.38-1.81.588-1.81h4.914a1 1 0 00.951-.69l1.519-4.674z" />
                </svg>
                {{ $t('nav.userMenu.myReputation') }}
              </button>

              <!-- Sentinel -->
              <button class="flex items-center gap-2 rounded-lg px-3 py-2 w-full text-sm text-foreground transition-colors hover:bg-muted" @click="navigateFromMenu('/dashboard/sentinel')">
                <svg class="h-4 w-4 text-muted-foreground" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M9 12.75L11.25 15 15 9.75m-3-7.036A11.959 11.959 0 013.598 6 11.99 11.99 0 003 9.749c0 5.592 3.824 10.29 9 11.623 5.176-1.332 9-6.03 9-11.622 0-1.31-.21-2.571-.598-3.751h-.152c-3.196 0-6.1-1.248-8.25-3.285z" />
                </svg>
                {{ $t('nav.userMenu.sentinel') }}
              </button>

              <!-- Activity log -->
              <button class="flex items-center gap-2 rounded-lg px-3 py-2 w-full text-sm text-foreground transition-colors hover:bg-muted" @click="navigateFromMenu('/activity-log')">
                <svg class="h-4 w-4 text-muted-foreground" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M9 12h6m-6 4h6M9 8h6M5.25 3.75h13.5v16.5H5.25z" />
                </svg>
                {{ $t('nav.userMenu.activityLog') }}
              </button>

              <!-- Help and safety (also the top bar's ? on wider windows) -->
              <button class="flex items-center gap-2 rounded-lg px-3 py-2 w-full text-sm text-foreground transition-colors hover:bg-muted" data-testid="menu-help" @click="navigateFromMenu('/safety/help')">
                <svg class="h-4 w-4 text-muted-foreground" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true">
                  <circle cx="12" cy="12" r="9" /><path d="M9.5 9.2a2.6 2.6 0 0 1 5 .9c0 1.7-2.5 2.2-2.5 3.9M12 17h.01" />
                </svg>
                {{ $t('nav.userMenu.helpSafety') }}
              </button>
              <button v-if="activeProfile && !activeProfile.local_child" class="flex items-center gap-2 rounded-lg px-3 min-h-11 w-full text-sm text-foreground hover:bg-muted" @click="userMenuOpen = false; emit('tour')">
                <svg class="w-4 h-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" aria-hidden="true">
                  <circle cx="12" cy="12" r="9" /><path d="m16 8-2.5 5.5L8 16l2.5-5.5Z" />
                </svg>
                {{ $t('common.tour.title') }}
              </button>
              <!-- Settings -->
              <button class="flex items-center gap-2 rounded-lg px-3 py-2 w-full text-sm text-foreground transition-colors hover:bg-muted" @click="userMenuOpen = false; openSettings()">
                <svg class="h-4 w-4 text-muted-foreground" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M10.325 4.317c.426-1.756 2.924-1.756 3.35 0a1.724 1.724 0 002.573 1.066c1.543-.94 3.31.826 2.37 2.37a1.724 1.724 0 001.066 2.573c1.756.426 1.756 2.924 0 3.35a1.724 1.724 0 00-1.066 2.573c.94 1.543-.826 3.31-2.37 2.37a1.724 1.724 0 00-2.573 1.066c-.426 1.756-2.924 1.756-3.35 0a1.724 1.724 0 00-2.573-1.066c-1.543.94-3.31-.826-2.37-2.37a1.724 1.724 0 00-1.066-2.573c-1.756-.426-1.756-2.924 0-3.35a1.724 1.724 0 001.066-2.573c-.94-1.543.826-3.31 2.37-2.37.996.608 2.296.07 2.572-1.065z" />
                  <path stroke-linecap="round" stroke-linejoin="round" d="M15 12a3 3 0 11-6 0 3 3 0 016 0z" />
                </svg>
                {{ $t('nav.userMenu.settings') }}
              </button>
              <button class="flex items-center gap-2 rounded-lg px-3 py-2 w-full text-sm text-foreground transition-colors hover:bg-muted" @click="requestDiagnostics">
                <svg class="h-4 w-4 text-muted-foreground" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M9.75 3.75h4.5m-6 0h7.5l-.75 4.5 3.75 7.5A3 3 0 0116.07 20.25H7.93a3 3 0 01-2.68-4.5L9 8.25l-.75-4.5z" />
                </svg>
                {{ diagnostics.enabled.value ? $t('common.diagnostics.active') : $t('common.diagnostics.enter') }}
              </button>
            </div>

            <div class="border-t border-border p-1">
              <button
                class="flex w-full items-center gap-2 rounded-lg px-3 py-2 text-sm text-foreground transition-colors hover:bg-muted"
                @click="handleSwitchProfile"
              >
                <svg class="h-4 w-4 text-muted-foreground" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M17 20h5v-2a4 4 0 00-3-3.87M9 20H4v-2a4 4 0 013-3.87m6-5a4 4 0 11-8 0 4 4 0 018 0zm6 0a4 4 0 11-8 0 4 4 0 018 0z" />
                </svg>
                {{ $t('nav.userMenu.switchUser') }}
                <span v-if="!isMobilePlatform" class="ms-auto text-xs text-muted-foreground">{{ shortcuts['switch-profile'] ? formatCombo(shortcuts['switch-profile'].keys) : '' }}</span>
              </button>
              <button
                class="flex w-full items-center gap-2 rounded-lg px-3 py-2 text-sm text-error transition-colors hover:bg-error/10"
                @click="handleSwitchProfile"
              >
                <svg class="h-4 w-4" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M17 16l4-4m0 0l-4-4m4 4H7m6 4v1a3 3 0 01-3 3H6a3 3 0 01-3-3V7a3 3 0 013-3h4a3 3 0 013 3v1" />
                </svg>
                {{ $t('nav.userMenu.lockAccount') }}
              </button>
            </div>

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

@media (width < 48rem) {
  .topbar { min-height: max(48px, 3rem); height: auto; padding-inline: 4px 10px; gap: 0; }
  .topbar--macos { padding-left: 80px; }
  .topbar-left { flex: 1; min-width: 0; }
  .phone-title {
    display: block;
    flex: 1;
    padding-inline: 0 4px;
    font-family: 'Libre Baskerville', 'DM Serif Display', Georgia, serif;
    font-size: 1.125rem;
    letter-spacing: -0.01em;
    line-height: 1.35;
  }
  .phone-title--root { padding-inline-start: 12px; font-size: 1.3125rem; }
  .topbar-mode-badge {
    flex: 0 1 auto;
    min-width: 0;
    margin-inline-start: 4px;
    padding-inline: 4px;
    text-transform: none;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .topbar-right { gap: 0; }
  .topbar .desktop-control, .topbar-search-placeholder, .topbar-search-kbd { display: none; }
  .phone-control { display: flex; }
  .account-dropdown {
    max-width: calc(100vw - 16px);
    max-height: calc(100dvh - 100% - var(--sat, env(safe-area-inset-top)) - var(--sab, env(safe-area-inset-bottom)) - 1rem);
    overflow-y: auto;
  }
  .account-dropdown button { min-height: 44px; }
  .topbar-search-wrapper { flex: none; padding: 0; }
  .topbar-icon-btn, .topbar-search, .user-menu > button {
    width: 44px;
    min-height: 44px;
    height: auto;
    flex-shrink: 0;
  }
  .topbar .topbar-search-wrapper .topbar-search { justify-content: center; background: transparent; }
  .topbar-search-wrapper--phone-field { display: none; }
  .topbar-search-icon { position: static; color: var(--app-muted-foreground); }
  .topbar-search-icon, .topbar-bell > svg, .phone-control > svg { width: 20px; height: 20px; }
  .topbar-bell-count { top: 4px; }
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

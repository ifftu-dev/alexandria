<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { getCurrentWindow } from '@tauri-apps/api/window'
import { useTutoringRoom } from '@/composables/useTutoringRoom'
import { useInterviews } from '@/composables/useInterviews'
import { usePlatform } from '@/composables/usePlatform'
import { useMode } from '@/composables/useMode'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { useSettings, useSetting } from '@/composables/useSettings'
import { useSettleIn } from '@/composables/useMotion'
import { isFullScreenTaskRoute } from './shellRoutes'
import AppSidebar from '@/components/layout/AppSidebar.vue'
import AppTopBar from '@/components/layout/AppTopBar.vue'
import AppBottomBar from '@/components/layout/AppBottomBar.vue'
import MobileTabBar from '@/components/layout/MobileTabBar.vue'
import TutoringPiP from '@/components/layout/TutoringPiP.vue'
import GlobalChatHost from '@/components/chat/GlobalChatHost.vue'
import OmniSearch from '@/components/omni/OmniSearch.vue'
import CourseCompletionModal from '@/components/course/CourseCompletionModal.vue'
import LeaveCourseOffer from '@/components/course/LeaveCourseOffer.vue'
import UnreviewedLocaleBanner from '@/components/i18n/UnreviewedLocaleBanner.vue'

// Players, settings, classrooms, and sessions own their internal layout.
// Let these views reach the content edges and manage their own scrolling.
const route = useRoute()
// The tab-bar layout, including a phone rotated onto its long edge.
const phoneViewport = window.matchMedia('(width < 768px), (width < 1024px) and (height < 768px) and (orientation: landscape)')
const phone = ref(phoneViewport.matches)
function updatePhone() { phone.value = phoneViewport.matches }
phoneViewport.addEventListener('change', updatePhone)
onUnmounted(() => phoneViewport.removeEventListener('change', updatePhone))
const fullScreenTask = computed(() => phone.value && isFullScreenTaskRoute(route.name))
const isImmersiveRoute = computed(() =>
  route.name === 'learn'
  || route.name === 'settings'
  || route.name === 'classroom'
  || route.name === 'tutoring-session'
  || route.name === 'interview-room'
  || route.name === 'interview-call'
  || route.name === 'interview-session'
  || route.name === 'panel-session',
)
// The player is full-bleed *and* owns a pinned prev/next footer that must sit
// directly on top of the mobile tab bar. The shell's mobile-content-padding
// (tab-bar clearance for scrolling pages) would instead float the whole
// full-height player up, leaving an empty band above the tab bar — so skip it
// here and let the footer clear the tab bar itself.
const isPlayerRoute = computed(() => route.name === 'learn')
const routeContent = ref<HTMLElement | null>(null)
const settleRoute = useSettleIn()
watch(() => route.path, () => {
  // Persistent media and assessment surfaces own their state and presentation.
  settleRoute(isImmersiveRoute.value ? null : routeContent.value)
}, { flush: 'post' })

// Sidebar collapsed state lives in the per-profile settings store
// (`ui.sidebar_collapsed`, scope=sync) so it propagates to the
// user's other devices.
const collapsedSetting = useSetting<boolean>('ui.sidebar_collapsed')
const { activeInterview } = useInterviews()
const { sessionStatus } = useTutoringRoom()
const inInterviewCall = computed(() => {
  const session = activeInterview.value?.session
  if (session?.status !== 'live') return false
  const onCallPage = (route.name === 'interview-session' || route.name === 'panel-session') && session.id === route.params.id
  return onCallPage || (!!sessionStatus.value && sessionStatus.value.session_id === session.tutoring_session_id)
})
const callSidebarOverride = ref<boolean | null>(null)
watch(inInterviewCall, () => { callSidebarOverride.value = null })
const sidebarCollapsed = computed({
  get: () => inInterviewCall.value ? callSidebarOverride.value ?? true : collapsedSetting.ref.value ?? false,
  set: (v: boolean) => {
    if (inInterviewCall.value) callSidebarOverride.value = v
    else void collapsedSetting.set(v)
  },
})
const { isMobilePlatform } = usePlatform()

// Mode/role drive the accent strip on the shell (see main.css
// `[data-mode]` / `[data-role]`) so the active surface is obvious.
const { mode } = useMode()
const { isParent } = useAccountStatus()

onMounted(async () => {
  await useSettings().initialize()
  if (!isMobilePlatform) {
    document.addEventListener('mousedown', onAppMouseDown)
  }
})

onUnmounted(() => {
  document.removeEventListener('mousedown', onAppMouseDown)
})

/** Drag the window from any non-interactive, non-scrollbar area. */
async function onAppMouseDown(e: MouseEvent) {
  if (e.button !== 0) return

  const target = e.target as HTMLElement | null
  if (!target) return

  // Skip interactive elements.
  if (target.closest(
    'button, input, textarea, select, a, video, audio, iframe, ' +
    '[role="option"], [role="slider"], [role="dialog"], ' +
    '[contenteditable="true"], .plugin-iframe'
  )) return

  // Skip scrollbar clicks. If the target (or a close ancestor) is
  // scrollable and the click lands within 16px of its right or bottom
  // edge, the user is probably grabbing the scrollbar.
  const scrollable = target.closest('.overflow-y-auto, .overflow-x-auto') as HTMLElement | null
  if (scrollable) {
    const rect = scrollable.getBoundingClientRect()
    const nearRight = e.clientX > rect.right - 16
    const nearBottom = e.clientY > rect.bottom - 16
    if (nearRight || nearBottom) return
  }

  // Skip text content areas — the user may want to select text.
  if (target.closest('.lesson-body, .prose, pre, code, [data-selectable]')) return

  const inTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window
  if (!inTauri) return

  try {
    await getCurrentWindow().startDragging()
  } catch {
    // Non-critical.
  }
}

function toggleSidebar() {
  sidebarCollapsed.value = !sidebarCollapsed.value
}
</script>

<template>
  <div
    class="flex flex-col h-full overflow-hidden bg-background"
    :class="fullScreenTask ? 'full-screen-task' : 'safe-area-top safe-area-lr'"
    :data-mode="mode === 'instructor' ? 'instructor' : undefined"
    :data-role="isParent ? 'parent' : undefined"
  >
    <!-- Topbar — spans full width above everything -->
    <AppTopBar v-if="!fullScreenTask" :sidebar-collapsed="sidebarCollapsed" @toggle-sidebar="toggleSidebar" />

    <!-- Machine-translation review notice for unreviewed locales -->
    <UnreviewedLocaleBanner />

    <!-- Below topbar: sidebar + content side by side -->
    <div class="flex flex-1 overflow-hidden">
      <!-- Sidebar — hidden on mobile -->
      <div v-if="!isMobilePlatform && !fullScreenTask" class="hidden md:flex relative h-full">
        <AppSidebar
          :collapsed="sidebarCollapsed"
          @toggle="toggleSidebar"
        />
      </div>

      <!-- Content area -->
      <main class="flex-1 min-w-0 min-h-0" :class="[isImmersiveRoute ? 'overflow-hidden' : 'overflow-y-auto', { 'mobile-content-padding': !isPlayerRoute && !fullScreenTask }]">
        <div ref="routeContent" :class="isImmersiveRoute ? 'h-full min-h-0 flex flex-col' : 'px-4 pt-6 pb-8 sm:px-6 lg:px-8'">
          <slot />
        </div>
      </main>

      <!-- Global chat: mounted once beside the routed page, so a thread and
           its draft survive navigation. Unmounted during assessments. -->
      <GlobalChatHost v-if="!fullScreenTask" />
    </div>

    <AppBottomBar v-if="!fullScreenTask" />

    <TutoringPiP />

    <!-- Bottom tab bar — visible only on mobile -->
    <MobileTabBar v-if="!fullScreenTask" />

    <!-- Global omni search palette (Cmd+K / Ctrl+K / "/") -->
    <OmniSearch />

    <!-- Global course-completion celebration (survives navigating away) -->
    <CourseCompletionModal />
    <LeaveCourseOffer />
  </div>
</template>

<style scoped>
.full-screen-task {
  padding: var(--sat, env(safe-area-inset-top)) var(--sar, env(safe-area-inset-right))
    var(--sab, env(safe-area-inset-bottom)) var(--sal, env(safe-area-inset-left));
}
:root.keyboard-open .full-screen-task { padding-bottom: 0; }
</style>

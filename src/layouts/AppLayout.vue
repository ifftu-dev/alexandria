<script setup lang="ts">
import { NAV_DESTINATIONS, useNavigationLayout } from '@/composables/useNavigationLayout'
import { useChatEntry } from '@/composables/useDisplayChoices'
import PhoneSearchAsk from '@/components/layout/PhoneSearchAsk.vue'
import GuidedTour from '@/components/layout/GuidedTour.vue'
import { computed, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { useTutoringRoom } from '@/composables/useTutoringRoom'
import { useInterviews } from '@/composables/useInterviews'
import { usePlatform } from '@/composables/usePlatform'
import { useMode } from '@/composables/useMode'
import { useSettings, useSetting } from '@/composables/useSettings'
import { useSettleIn } from '@/composables/useMotion'
import { startPresence } from '@/composables/usePresence'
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
import { isFullScreenTaskRoute, isImmersiveRoute as isImmersive } from './shellRoutes'

// Route layout rules (see shellRoutes.ts): immersive routes own their
// internal layout and scrolling; full-screen tasks (the player and calls)
// also drop the top bar and tab bar at phone width.
// Online status: tell the backend whenever Alexandria comes on or leaves the screen.
startPresence()
const tour = ref<InstanceType<typeof GuidedTour> | null>(null)
const route = useRoute()
const tourLanding = computed(() => NAV_DESTINATIONS.some(
  destination => destination.supportsLanding && destination.path.split('?')[0] === route.path,
))
const { isMobilePlatform, platform } = usePlatform()
// The tab-bar layout, including a phone rotated onto its long edge.
const phoneViewport = window.matchMedia('(width < 768px), (width < 1024px) and (height < 768px) and (orientation: landscape)')
const phone = ref(phoneViewport.matches)
function updatePhone() { phone.value = phoneViewport.matches }
phoneViewport.addEventListener('change', updatePhone)
onUnmounted(() => phoneViewport.removeEventListener('change', updatePhone))
// A tiled desktop window still needs its top bar for dragging. In a browser
// without a native platform, keep the responsive phone preview.
const fullScreenTask = computed(() =>
  (isMobilePlatform || platform === 'unknown') && phone.value && isFullScreenTaskRoute(route.name),
)
const isImmersiveRoute = computed(() => isImmersive(route.name))
// With chat inside search, each tab's root page opens with a "Search or ask
// anything" field (phone widths only; see PhoneSearchAsk).
const chatEntry = useChatEntry()
const { mobileTabs } = useNavigationLayout()
const phoneSearchAsk = computed(() =>
  chatEntry.value === 'search' && !isImmersiveRoute.value &&
  mobileTabs.value.some((tab) => tab.path.split('?')[0] === route.path.replace(/\/$/, '')),
)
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

// Mode/role drive the accent strip on the shell (see main.css
// `[data-mode]` / `[data-role]`) so the active surface is obvious.
const { mode, isGuardianMode } = useMode()

onMounted(() => useSettings().initialize())

function toggleSidebar() {
  sidebarCollapsed.value = !sidebarCollapsed.value
}
</script>

<template>
  <div
    class="flex flex-col h-full overflow-hidden bg-background"
    :class="fullScreenTask && route.name !== 'learn' ? 'full-screen-task' : 'safe-area-top safe-area-lr'"
    :data-mode="mode === 'instructor' ? 'instructor' : undefined"
    :data-role="isGuardianMode ? 'parent' : undefined"
  >
    <!-- Topbar — spans full width above everything -->
    <AppTopBar v-if="!fullScreenTask" :sidebar-collapsed="sidebarCollapsed" @toggle-sidebar="toggleSidebar" @tour="tour?.start()" />
    <GuidedTour ref="tour" :landing="tourLanding" />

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
      <!-- Scrolling pages end with room for the chat button. Immersive routes
           and full-screen tasks fill the area without bottom tab padding. -->
      <main class="flex-1 min-w-0 min-h-0" :class="[isImmersiveRoute ? 'overflow-hidden' : 'overflow-y-auto', { 'mobile-content-padding': !isImmersiveRoute && !fullScreenTask }]">
        <div ref="routeContent" :key="route.name === 'learn' ? route.path : undefined" :class="isImmersiveRoute ? 'h-full min-h-0 flex flex-col' : 'px-4 pt-6 pb-8 sm:px-6 lg:px-8'">
          <div v-if="phoneSearchAsk" class="mb-4 md:hidden">
            <PhoneSearchAsk />
          </div>
          <slot />
        </div>
      </main>

      <!-- Global chat: mounted once beside the routed page, so a thread and
           its draft survive navigation. Unmounted during assessments. -->
      <GlobalChatHost v-if="!fullScreenTask || route.name === 'learn'" />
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

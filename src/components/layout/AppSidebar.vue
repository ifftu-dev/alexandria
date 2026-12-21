<script setup lang="ts">
import { ref, computed, nextTick, onMounted, onUnmounted, watch } from 'vue'
import { useRouter, useRoute } from 'vue-router'
import SidebarSkillGraph from '@/components/layout/SidebarSkillGraph.vue'
import TickerText from '@/components/layout/TickerText.vue'
import { useTutoringRoom } from '@/composables/useTutoringRoom'
import { useClassroom } from '@/composables/useClassroom'
import { useSetting } from '@/composables/useSettings'
import { useMode } from '@/composables/useMode'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { useGuardianApprovals } from '@/composables/useGuardianApprovals'
import { useLocalApi } from '@/composables/useLocalApi'
import { useNavigationLayout } from '@/composables/useNavigationLayout'

const props = defineProps<{ collapsed: boolean }>()
const emit = defineEmits<{ toggle: [] }>()
const router = useRouter()
const route = useRoute()
const { tutoringSessions: tutoringSessionsList, refreshSessions } = useTutoringRoom()
const { invoke } = useLocalApi()

const isActive = (path: string) => {
  if (path === '/discussions' && route.path.startsWith('/opinions')) return true
  if (path === '/home') return route.path === '/home'
  if (path === '/instructor/inbox' && route.path.startsWith('/instructor/review/')) return true
  if (path === '/instructor') return route.path === '/instructor'
  return route.path === path || route.path.startsWith(path + '/')
}

// =========================================
// Primary nav — driven by useNavigationLayout() (device-local sidebar layout,
// respecting active role & permissions).
const { isInstructorMode } = useMode()
const { isParent } = useAccountStatus()
const {
  desktopPrimaryNav: primaryNav,
  desktopHiddenNav,
  desktopLayout,
} = useNavigationLayout()

const visibleSections = computed(() =>
  desktopLayout.value.sections.filter(
    (s) => !desktopLayout.value.hiddenSections.includes(s) && s !== 'skill_graph',
  ),
)
// The skill graph is pinned to the sidebar's foot rather than scrolling with the nav.
const showSkillGraph = computed(() =>
  desktopLayout.value.sections.includes('skill_graph')
    && !desktopLayout.value.hiddenSections.includes('skill_graph'),
)
const hasHiddenDesktopItems = computed(
  () => desktopHiddenNav.value.length > 0 || desktopLayout.value.hiddenSections.length > 0,
)


// Pending-review count for the instructor Inbox badge. Refreshed on
// route change so acting on an item clears the badge promptly.
const inboxCount = ref(0)
// Requests a child is waiting on this guardian to answer, for the red count
// on "My Children".
const { waitingCount: childRequests, refreshFromChildren } = useGuardianApprovals()
watch([() => route.path, isParent], () => {
  if (isParent.value) void refreshFromChildren()
})
async function refreshInboxCount() {
  if (!isInstructorMode.value) {
    inboxCount.value = 0
    return
  }
  try {
    const items = await invoke<{ id: string }[]>('instructor_inbox')
    inboxCount.value = items.length
  } catch {
    inboxCount.value = 0
  }
}
onMounted(refreshInboxCount)
watch([() => route.path, isInstructorMode], () => void refreshInboxCount())

function navigate(path: string) {
  router.push(path)
}

// =========================================
// Collapsible section state — per-profile settings store
// (`ui.sidebar_sections`, scope=sync) so a user's section preferences
// follow them across devices.
type SectionKey = 'tutoring' | 'classrooms' | 'skill_graph'

const sectionsSetting = useSetting<Record<string, boolean>>('ui.sidebar_sections')
const sectionState = computed<Record<string, boolean>>(() => ({
  tutoring: true,
  classrooms: true,
  skill_graph: true,
  ...(sectionsSetting.ref.value ?? {}),
}))

function toggleSection(key: SectionKey) {
  const next = { ...sectionState.value, [key]: !sectionState.value[key] }
  void sectionsSetting.set(next)
}

const isSectionOpen = (key: SectionKey) => sectionState.value[key] !== false

// The nav fades at its foot while more of it sits below the pinned graph.
const navEl = ref<HTMLElement | null>(null)
const navMore = ref(false)
function updateNavMore() {
  const el = navEl.value
  navMore.value = !!el && el.scrollTop + el.clientHeight < el.scrollHeight - 2
}
let navResize: ResizeObserver | null = null
onMounted(() => {
  updateNavMore()
  if (typeof ResizeObserver === 'undefined' || !navEl.value) return
  navResize = new ResizeObserver(updateNavMore)
  navResize.observe(navEl.value)
})
onUnmounted(() => navResize?.disconnect())

// =========================================
// Tutoring sessions (real data from backend)
// =========================================
const tutoringPreviews = ref<{ id: string; title: string; initials: string; status: string }[]>([])

onMounted(async () => {
  await refreshSessions()
  updateTutoringPreviews()
})

function updateTutoringPreviews() {
  tutoringPreviews.value = tutoringSessionsList.value.slice(0, 4).map(s => ({
    id: s.id,
    title: s.title,
    initials: s.title.split(' ').slice(0, 2).map(w => w[0] || '').join('').toUpperCase() || 'T',
    status: s.status,
  }))
}

// =========================================
// Classrooms (real data)
// =========================================
const { classrooms, loadClassrooms } = useClassroom()

onMounted(async () => {
  try { await loadClassrooms() } catch { /* not logged in yet */ }
})

const classroomPreviews = computed(() =>
  classrooms.value.slice(0, 4).map(c => ({
    id: c.id,
    name: c.name,
    initial: (c.icon_emoji ?? c.name.charAt(0)).toUpperCase(),
    member_count: c.member_count,
  }))
)

function sectionLinkActive(section: 'tutoring' | 'classrooms') {
  const path = '/' + section
  if (!isActive(path)) return false
  if (props.collapsed || !isSectionOpen(section)) return true
  const previews = section === 'tutoring' ? tutoringPreviews.value : classroomPreviews.value
  return !previews.some(preview => isActive(path + '/' + preview.id))
}

// List contents change the nav's height without resizing it.
watch([primaryNav, visibleSections, tutoringPreviews, classroomPreviews, sectionState], () => {
  void nextTick(updateNavMore)
}, { flush: 'post' })
</script>

<template>
  <aside
    :class="[
      'sb-root',
      collapsed ? 'sb-root--collapsed' : 'sb-root--expanded',
    ]"
  >
    <!-- Scrollable nav area -->
    <nav ref="navEl" class="sb-nav" :class="{ 'sb-nav--more': navMore }" @scroll.passive="updateNavMore">

      <!-- ═══════════════════════════════════════ -->
      <!-- Primary nav — flat items                -->
      <!-- ═══════════════════════════════════════ -->
      <div class="sb-group">
        <button
          v-for="item in primaryNav"
          :key="item.id"
          :data-tour="`nav-${item.id}`"
          :class="['sb-item pressable', { 'sb-item--active': isActive(item.path) }]"
          :aria-current="isActive(item.path) ? 'page' : undefined"
          :title="collapsed ? $t(item.labelKey) : undefined"
          @click="navigate(item.path)"
        >
          <svg v-if="item.icon" class="sb-icon" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75">
            <path stroke-linecap="round" stroke-linejoin="round" :d="item.icon" />
          </svg>
          <svg v-else class="sb-icon" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75">
            <circle cx="12" cy="12" r="8.25" />
            <circle cx="12" cy="12" r="4.5" />
            <circle cx="12" cy="12" r="0.75" fill="currentColor" />
          </svg>
          <span class="sb-label">{{ $t(item.labelKey) }}</span>
          <span
            v-if="item.path === '/instructor/inbox' && inboxCount > 0 && !collapsed"
            class="ml-auto rounded-full bg-error px-1.5 text-[10px] font-bold leading-4 text-white"
          >
            {{ inboxCount }}
          </span>
          <span
            v-if="item.path === '/guardian' && childRequests > 0 && !collapsed"
            class="ml-auto rounded-full bg-error px-1.5 text-[10px] font-bold leading-4 text-white"
            data-testid="sidebar-child-requests"
          >
            {{ childRequests }}
          </span>
        </button>
        <button
          v-if="hasHiddenDesktopItems"
          :class="['sb-item pressable', { 'sb-item--active': isActive('/more') }]"
          :aria-current="isActive('/more') ? 'page' : undefined"
          :title="collapsed ? $t('nav.more.hiddenSidebarTitle') : undefined"
          data-testid="sidebar-more-link"
          @click="navigate('/more')"
        >
          <svg class="sb-icon" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75">
            <path stroke-linecap="round" stroke-linejoin="round" d="M4 6h16M4 12h16M4 18h16" />
          </svg>
          <span class="sb-label">{{ $t('nav.more.hiddenSidebarTitle') }}</span>
        </button>
      </div>

      <template v-for="sec in visibleSections" :key="sec">
        <template v-if="sec === 'tutoring'">
          <div class="sb-separator" />
          <!-- Tutoring previews -->
          <div class="sb-group">
            <div class="sb-section-header">
              <button
                :class="['sb-item pressable', { 'sb-item--active': sectionLinkActive('tutoring') }]"
                :aria-current="sectionLinkActive('tutoring') ? 'page' : undefined"
                :title="collapsed ? $t('nav.sections.liveTutoring') : undefined"
                @click="navigate('/tutoring')"
              >
                <svg class="sb-icon" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M15 10l4.553-2.276A1 1 0 0121 8.618v6.764a1 1 0 01-1.447.894L15 14M5 18h8a2 2 0 002-2V8a2 2 0 00-2-2H5a2 2 0 00-2 2v8a2 2 0 002 2z" />
                </svg>
                <span class="sb-label">{{ $t('nav.sections.liveTutoring') }}</span>
              </button>
              <button
                v-if="!collapsed"
                class="sb-section-chevron pressable"
                :aria-label="$t('nav.sections.liveTutoring')"
                :aria-expanded="isSectionOpen('tutoring')"
                @click.stop="toggleSection('tutoring')"
              >
                <svg :class="['h-3.5 w-3.5 transition-transform duration-(--duration-base) ease-(--ease-settle)', isSectionOpen('tutoring') ? '' : '-rotate-90']" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2.5">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M19 9l-7 7-7-7" />
                </svg>
              </button>
            </div>

            <!-- Inline previews -->
            <Transition
              enter-active-class="transition-all duration-(--duration-base) ease-(--ease-settle)"
              enter-from-class="max-h-0 opacity-0"
              enter-to-class="max-h-96 opacity-100"
              leave-active-class="transition-all duration-(--duration-fast) ease-in"
              leave-from-class="max-h-96 opacity-100"
              leave-to-class="max-h-0 opacity-0"
            >
              <div v-if="isSectionOpen('tutoring') && !collapsed" class="sb-preview-list">
                <template v-if="tutoringPreviews.length > 0">
                  <button
                    v-for="session in tutoringPreviews"
                    :key="session.id"
                    class="sb-preview-card pressable group"
                    :aria-current="isActive(`/tutoring/${session.id}`) ? 'page' : undefined"
                    @click="navigate(`/tutoring/${session.id}`)"
                  >
                    <div class="sb-avatar">{{ session.initials }}</div>
                    <div class="min-w-0 flex-1 sb-preview-title-slot">
                      <TickerText class="sb-preview-title" :text="session.title" />
                    </div>
                    <span v-if="session.status === 'active'" class="sb-status-icon" :title="$t('nav.status.active')"><span class="sb-live-dot" style="background: #22c55e" /></span>
                    <span v-else-if="session.status === 'ended'" class="sb-status-icon sb-status-ended" :title="$t('nav.status.ended')">
                      <svg class="h-3 w-3" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2.5"><path stroke-linecap="round" stroke-linejoin="round" d="M5 13l4 4L19 7" /></svg>
                    </span>
                    <span v-else class="sb-status-icon sb-status-ended" :title="$t('nav.status.cancelled')">
                      <svg class="h-3 w-3" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2.5"><path stroke-linecap="round" stroke-linejoin="round" d="M6 18L18 6M6 6l12 12" /></svg>
                    </span>
                  </button>
                  <button class="sb-view-all" @click="navigate('/tutoring')">
                    <svg class="sb-view-all-icon" aria-hidden="true" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2.5"><path stroke-linecap="round" stroke-linejoin="round" d="M9 5l7 7-7 7" /></svg>
                    {{ $t('nav.sections.viewAllSessions') }}
                  </button>
                </template>
                <p v-else class="sb-empty-hint">{{ $t('nav.sections.noSessions') }}</p>
              </div>
            </Transition>
          </div>
        </template>

        <template v-else-if="sec === 'classrooms'">
          <div class="sb-separator" />
          <!-- Class previews -->
          <div class="sb-group" data-tour="section-classrooms">
            <div class="sb-section-header">
              <button
                :class="['sb-item pressable', { 'sb-item--active': sectionLinkActive('classrooms') }]"
                :aria-current="sectionLinkActive('classrooms') ? 'page' : undefined"
                :title="collapsed ? $t('nav.sections.classrooms') : undefined"
                @click="navigate('/classrooms')"
              >
                <svg class="sb-icon" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M18 18.72a9.094 9.094 0 003.741-.479 3 3 0 00-4.682-2.72m.94 3.198l.001.031c0 .225-.012.447-.037.666A11.944 11.944 0 0112 21c-2.17 0-4.207-.576-5.963-1.584A6.062 6.062 0 016 18.719m12 0a5.971 5.971 0 00-.941-3.197m0 0A5.995 5.995 0 0012 12.75a5.995 5.995 0 00-5.058 2.772m0 0a3 3 0 00-4.681 2.72 8.986 8.986 0 003.74.477m.94-3.197a5.971 5.971 0 00-.94 3.197M15 6.75a3 3 0 11-6 0 3 3 0 016 0zm6 3a2.25 2.25 0 11-4.5 0 2.25 2.25 0 014.5 0zm-13.5 0a2.25 2.25 0 11-4.5 0 2.25 2.25 0 014.5 0z" />
                </svg>
                <span class="sb-label">{{ $t('nav.sections.classrooms') }}</span>
              </button>
              <button
                v-if="!collapsed"
                class="sb-section-chevron pressable"
                :aria-label="$t('nav.sections.classrooms')"
                :aria-expanded="isSectionOpen('classrooms')"
                @click.stop="toggleSection('classrooms')"
              >
                <svg :class="['h-3.5 w-3.5 transition-transform duration-(--duration-base) ease-(--ease-settle)', isSectionOpen('classrooms') ? '' : '-rotate-90']" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2.5">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M19 9l-7 7-7-7" />
                </svg>
              </button>
            </div>

            <!-- Inline previews -->
            <Transition
              enter-active-class="transition-all duration-(--duration-base) ease-(--ease-settle)"
              enter-from-class="max-h-0 opacity-0"
              enter-to-class="max-h-96 opacity-100"
              leave-active-class="transition-all duration-(--duration-fast) ease-in"
              leave-from-class="max-h-96 opacity-100"
              leave-to-class="max-h-0 opacity-0"
            >
              <div v-if="isSectionOpen('classrooms') && !collapsed" class="sb-preview-list">
                <template v-if="classroomPreviews.length > 0">
                  <button
                    v-for="classroom in classroomPreviews"
                    :key="classroom.id"
                    class="sb-preview-card pressable group"
                    :aria-current="isActive(`/classrooms/${classroom.id}`) ? 'page' : undefined"
                    @click="navigate(`/classrooms/${classroom.id}`)"
                  >
                    <div class="sb-avatar">{{ classroom.initial }}</div>
                    <div class="min-w-0 flex-1 sb-preview-title-slot">
                      <TickerText class="sb-preview-title" :text="classroom.name" />
                      <span class="sb-preview-meta">{{ $t('nav.sections.memberCount', { count: classroom.member_count ?? 0 }, classroom.member_count ?? 0) }}</span>
                    </div>
                  </button>
                  <button class="sb-view-all" @click="navigate('/classrooms')">
                    <svg class="sb-view-all-icon" aria-hidden="true" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2.5"><path stroke-linecap="round" stroke-linejoin="round" d="M9 5l7 7-7 7" /></svg>
                    {{ $t('nav.sections.viewAllClassrooms') }}
                  </button>
                </template>
                <p v-else class="sb-empty-hint">{{ $t('nav.sections.noClassrooms') }}</p>
              </div>
            </Transition>
          </div>
        </template>
      </template>
    </nav>

    <!-- Skill graph, pinned to the foot: the nav above scrolls, this never does. -->
    <div v-if="showSkillGraph && collapsed" class="sb-skill-graph-collapsed" data-tour="skill-graph">
      <button :class="['sb-item pressable', { 'sb-item--active': isActive('/skills') }]" :aria-current="isActive('/skills') ? 'page' : undefined" :title="$t('nav.sections.skillGraph')" @click="navigate('/skills')">
        <svg class="sb-icon" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75">
          <path stroke-linecap="round" stroke-linejoin="round" d="M3.75 6A2.25 2.25 0 016 3.75h2.25A2.25 2.25 0 0110.5 6v2.25a2.25 2.25 0 01-2.25 2.25H6a2.25 2.25 0 01-2.25-2.25V6zM3.75 15.75A2.25 2.25 0 016 13.5h2.25a2.25 2.25 0 012.25 2.25V18a2.25 2.25 0 01-2.25 2.25H6A2.25 2.25 0 013.75 18v-2.25zM13.5 6a2.25 2.25 0 012.25-2.25H18A2.25 2.25 0 0120.25 6v2.25A2.25 2.25 0 0118 10.5h-2.25a2.25 2.25 0 01-2.25-2.25V6zM13.5 15.75a2.25 2.25 0 012.25-2.25H18a2.25 2.25 0 012.25 2.25V18A2.25 2.25 0 0118 20.25h-2.25A2.25 2.25 0 0113.5 18v-2.25z" />
        </svg>
      </button>
    </div>
    <section v-else-if="showSkillGraph" class="sb-pinned" data-tour="skill-graph" :aria-label="$t('nav.sections.skillGraph')">
      <div :class="['sb-graph-controls', { 'sb-graph-controls--open': isSectionOpen('skill_graph') }]">
        <button
          class="sb-section-chevron pressable"
          :aria-label="$t('nav.sections.skillGraph')"
          :aria-expanded="isSectionOpen('skill_graph')"
          aria-controls="sb-skill-graph"
          data-testid="sidebar-skill-graph-fold"
          @click.stop="toggleSection('skill_graph'); nextTick(updateNavMore)"
        >
          <svg :class="['h-3.5 w-3.5 transition-transform duration-(--duration-base) ease-(--ease-settle)', isSectionOpen('skill_graph') ? '' : 'rotate-180']" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2.5">
            <path stroke-linecap="round" stroke-linejoin="round" d="M19 9l-7 7-7-7" />
          </svg>
        </button>
      </div>
      <div v-if="isSectionOpen('skill_graph')" id="sb-skill-graph" class="sb-skill-graph">
        <SidebarSkillGraph />
      </div>
    </section>

  </aside>
</template>

<style scoped>
/* ═══════════════════════════════════════════
   Root layout
   ═══════════════════════════════════════════ */

.sb-root {
  position: relative;
  display: flex;
  height: 100%;
  flex-direction: column;
  overflow: hidden;
  border-right: 1px solid var(--app-border);
  background: var(--app-background);
  transition: width var(--transition-slow);
}

.sb-root--expanded { width: 15rem; }   /* 240px — slightly tighter than before */
.sb-root--collapsed { width: 4rem; }

.sb-nav {
  flex: 1;
  overflow-y: auto;
  overflow-x: hidden;
  padding: 0.75rem 0.5rem;
  display: flex;
  flex-direction: column;
  gap: 0.125rem;                          /* tight gap between groups */
}

/* ═══════════════════════════════════════════
   Groups + separator
   ═══════════════════════════════════════════ */

.sb-group {
  display: flex;
  flex-direction: column;
  gap: 0.0625rem;                         /* 1px visual gap between items */
}

.sb-separator {
  height: 1px;
  margin: 0.5rem 0;
  background: var(--app-border);
  opacity: 0.5;
}

/* ═══════════════════════════════════════════
   Nav items — uniform height, icon, label
   ═══════════════════════════════════════════ */

.sb-item {
  position: relative;
  display: flex;
  align-items: center;
  gap: 0.5rem;
  width: 100%;
  min-width: 0;
  padding: 0.125rem 0.25rem;
  border: none;
  border-radius: 0.5rem;
  background: transparent;
  color: var(--app-muted-foreground);
  font-size: 0.875rem;                   /* 14px */
  font-weight: 500;
  line-height: 1;
  cursor: pointer;
  text-align: start;
}

/* Items hold no controls; their content takes no pointer, so a press on the
   unwrapped label still reaches the item (WebKit drops :active on a clipped child). */
.sb-item > * {
  pointer-events: none;
}

.sb-icon {
  box-sizing: content-box;
  width: 1.125rem;
  height: 1.125rem;
  padding: 0.375rem;
  flex-shrink: 0;
  border-radius: 0.5rem;
  /* The selection tile settles in as the active item changes; Reduced and Off
     drop the duration with every other transition. */
  transition: background-color var(--transition-base), color var(--transition-base);
}

.sb-item:is(:hover, :focus-visible) .sb-icon,
.sb-view-all:is(:hover, :focus-visible) .sb-view-all-icon,
.sb-section-chevron:is(:hover, :focus-visible) {
  background: color-mix(in srgb, var(--app-primary) 16%, transparent);
  color: var(--app-primary-ink);
}

.sb-preview-card:is(:hover, :focus-visible) .sb-avatar {
  --sb-avatar-background: color-mix(in srgb, var(--app-primary) 16%, var(--app-background));
  background: var(--sb-avatar-background);
  color: var(--app-primary-text);
  color: contrast-color(var(--sb-avatar-background));
}

.sb-item--active .sb-icon,
.sb-item--active:is(:hover, :focus-visible) .sb-icon,
.sb-preview-card[aria-current='page'] .sb-avatar,
.sb-preview-card[aria-current='page']:is(:hover, :focus-visible) .sb-avatar {
  background: var(--app-primary);
  color: var(--app-primary-foreground);
  color: contrast-color(var(--app-primary));
}

.sb-root--collapsed .sb-item {
  justify-content: center;
  gap: 0;
}

.sb-label {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  transition: opacity var(--transition-slow), width var(--transition-slow);
}

.sb-root--collapsed .sb-label {
  opacity: 0;
  width: 0;
  overflow: hidden;
}

.sb-section-header {
  display: flex;
  align-items: center;
  padding-inline-end: 0.25rem;
}

.sb-root--collapsed .sb-section-header { padding-inline-end: 0; }

.sb-section-chevron {
  display: flex;
  align-items: center;
  justify-content: center;
  flex: none;
  width: 1.75rem;
  height: 1.75rem;
  border-radius: 0.5rem;
  background: none;
  border: none;
  color: var(--app-muted-foreground);
  cursor: pointer;
}

/* ═══════════════════════════════════════════
   Inline preview cards
   ═══════════════════════════════════════════ */

.sb-preview-list {
  padding: 0.125rem 0.375rem 0.375rem;
  display: flex;
  flex-direction: column;
  gap: 0.125rem;
  overflow: hidden;
}

.sb-preview-card {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  padding: 0.375rem 0.5rem;
  border-radius: 0.5rem;
  text-decoration: none;
  cursor: pointer;
  text-align: start;
  width: 100%;
  background: transparent;
  border: none;
  color: inherit;
}

.sb-avatar {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 1.5rem;
  height: 1.5rem;
  border-radius: 0.375rem;
  background: var(--app-muted);
  color: var(--app-muted-foreground);
  color: contrast-color(var(--app-muted));
  font-size: 0.5rem;
  font-weight: 700;
  flex-shrink: 0;
}

.sb-preview-title-slot :deep(.sb-preview-title) {
  font-size: 0.875rem;
  font-weight: 500;
  color: var(--app-foreground);
  line-height: 1.3;
}

.sb-preview-title-slot {
  min-width: 0;
  overflow: hidden;
}

.sb-preview-meta {
  font-size: 0.6875rem;
  color: var(--app-muted-foreground);
  line-height: 1.2;
}

/* ═══════════════════════════════════════════
   Status indicators
   ═══════════════════════════════════════════ */

.sb-status-icon {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 1rem;
  height: 1rem;
  flex-shrink: 0;
}

.sb-live-dot {
  width: 0.375rem;
  height: 0.375rem;
  border-radius: 50%;
  position: relative;
}

.sb-live-dot::before {
  content: '';
  position: absolute;
  inset: 0;
  border-radius: 50%;
  background: inherit;
  animation: sb-ping var(--duration-emphasis) cubic-bezier(0, 0, 0.2, 1) both;
}

.sb-status-ended {
  color: var(--app-muted-foreground);
  opacity: 0.4;
}

/* ═══════════════════════════════════════════
   "View all" link
   ═══════════════════════════════════════════ */

.sb-view-all {
  display: flex;
  align-items: center;
  gap: 0.25rem;
  padding: 0.25rem 0.5rem;
  margin-top: 0.125rem;
  font-size: 0.75rem;
  font-weight: 500;
  color: var(--app-primary-ink);
  opacity: 0.7;
  background: none;
  border: none;
  cursor: pointer;
  transition: opacity var(--duration-fast);
}

.sb-view-all:hover {
  opacity: 1;
}

.sb-empty-hint {
  font-size: 0.75rem;
  color: var(--app-muted-foreground);
  opacity: 0.6;
  padding: 0.25rem 0.5rem;
  margin: 0;
}

.sb-view-all-icon {
  box-sizing: content-box;
  width: 0.75rem;
  height: 0.75rem;
  padding: 0.25rem;
  border-radius: 0.375rem;
}

/* ═══════════════════════════════════════════
   Skill Graph widget
   ═══════════════════════════════════════════ */

.sb-nav {
  min-height: 7.5rem;
}

.sb-nav--more {
  mask-image: linear-gradient(to bottom, #000 calc(100% - 1.5rem), transparent);
}

.sb-pinned {
  position: relative;
  flex: none;
  display: flex;
  flex-direction: column;
  min-height: 0;
  max-height: 52%;
  border-top: 1px solid var(--app-border);
  background: var(--app-background);
}

.sb-graph-controls {
  padding: 0.25rem;
}

.sb-graph-controls--open {
  position: absolute;
  inset-block-start: 0;
  inset-inline-start: 0;
  z-index: 2;
}

.sb-pinned :deep(.sidebar-web) { --web-graph-height: 150px; }
.sb-pinned :deep(.sidebar-fields) { max-height: 5.25rem; }

/* Short windows: a smaller graph and legend, so the nav above keeps room. */
@media (height < 780px) {
  .sb-pinned :deep(.sidebar-web) { --web-graph-height: 116px; }
  .sb-pinned :deep(.sidebar-fields) { max-height: 3.5rem; }
}

.sb-skill-graph {
  min-height: 0;
  overflow-x: hidden;
  overflow-y: auto;
}

.sb-skill-graph-collapsed {
  border-top: 1px solid var(--app-border);
  padding: 0.25rem 0.5rem;
  flex: none;
  overflow: hidden;
}

/* ═══════════════════════════════════════════
   Animations
   ═══════════════════════════════════════════ */

@keyframes sb-ping {
  75%, 100% {
    transform: scale(2.5);
    opacity: 0;
  }
}
</style>

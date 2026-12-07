<script setup lang="ts">
import { ref, computed, onMounted, watch } from 'vue'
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

defineProps<{ collapsed: boolean }>()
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
  return route.path.startsWith(path)
}

// =========================================
// Primary nav — branches by surface: learner mode, instructor mode,
// or parent role (parents get the oversight-first nav).
const { isInstructorMode } = useMode()
const { isParent, isInstructor } = useAccountStatus()

interface NavItem {
  path: string
  labelKey?: string
  label?: string
  icon: string
}

const LEARNER_NAV: NavItem[] = [
  { path: '/home', labelKey: 'nav.primary.home', icon: 'M3 12l2-2m0 0l7-7 7 7M5 10v10a1 1 0 001 1h3m10-11l2 2m-2-2v10a1 1 0 01-1 1h-3m-6 0a1 1 0 001-1v-4a1 1 0 011-1h2a1 1 0 011 1v4a1 1 0 001 1m-6 0h6' },
  { path: '/discussions', labelKey: 'nav.primary.opinions', icon: 'M7 8h10M7 12h4m1 8l-4-4H5a2 2 0 01-2-2V6a2 2 0 012-2h14a2 2 0 012 2v8a2 2 0 01-2 2h-3l-4 4z' },
  { path: '/community', labelKey: 'nav.primary.community', icon: 'M3 6l3 1m0 0l-3 9a5.002 5.002 0 006.001 0M6 7l3 9M6 7l6-2m6 2l3-1m-3 1l-3 9a5.002 5.002 0 006.001 0M18 7l3 9m-3-9l-6-2m0-2v2m0 16V5m0 16H9m3 0h3' },
  { path: '/skills', labelKey: 'nav.primary.skillsAndCredentials', icon: 'M3.75 6A2.25 2.25 0 016 3.75h2.25A2.25 2.25 0 0110.5 6v2.25a2.25 2.25 0 01-2.25 2.25H6a2.25 2.25 0 01-2.25-2.25V6zM3.75 15.75A2.25 2.25 0 016 13.5h2.25a2.25 2.25 0 012.25 2.25V18a2.25 2.25 0 01-2.25 2.25H6A2.25 2.25 0 013.75 18v-2.25zM13.5 6a2.25 2.25 0 012.25-2.25H18A2.25 2.25 0 0120.25 6v2.25A2.25 2.25 0 0118 10.5h-2.25a2.25 2.25 0 01-2.25-2.25V6zM13.5 15.75a2.25 2.25 0 012.25-2.25H18a2.25 2.25 0 012.25 2.25V18A2.25 2.25 0 0118 20.25h-2.25A2.25 2.25 0 0113.5 18v-2.25z' },
  { path: '/goals', labelKey: 'nav.primary.goals', icon: '' }, // circles drawn separately below
]

const INSTRUCTOR_NAV: NavItem[] = [
  { path: '/instructor', labelKey: 'nav.primary.dashboard', icon: 'M3 13.125C3 12.504 3.504 12 4.125 12h2.25c.621 0 1.125.504 1.125 1.125v6.75C7.5 20.496 6.996 21 6.375 21h-2.25A1.125 1.125 0 013 19.875v-6.75zM9.75 8.625c0-.621.504-1.125 1.125-1.125h2.25c.621 0 1.125.504 1.125 1.125v11.25c0 .621-.504 1.125-1.125 1.125h-2.25a1.125 1.125 0 01-1.125-1.125V8.625zM16.5 4.125c0-.621.504-1.125 1.125-1.125h2.25C20.496 3 21 3.504 21 4.125v15.75c0 .621-.504 1.125-1.125 1.125h-2.25a1.125 1.125 0 01-1.125-1.125V4.125z' },
  { path: '/interviews', labelKey: 'nav.primary.interviews', icon: 'M8.25 6.75h7.5M8.25 10.5h7.5M8.25 14.25h4.5M6 21h12a2.25 2.25 0 002.25-2.25V5.25A2.25 2.25 0 0018 3H6a2.25 2.25 0 00-2.25 2.25v13.5A2.25 2.25 0 006 21z' },
  { path: '/instructor/courses', labelKey: 'nav.primary.myCourses', icon: 'M12 6.253v13m0-13C10.832 5.477 9.246 5 7.5 5S4.168 5.477 3 6.253v13C4.168 18.477 5.754 18 7.5 18s3.332.477 4.5 1.253m0-13C13.168 5.477 14.754 5 16.5 5c1.747 0 3.332.477 4.5 1.253v13C19.832 18.477 18.247 18 16.5 18c-1.746 0-3.332.477-4.5 1.253' },
  { path: '/instructor/team', labelKey: 'instructor.workspace.team', icon: 'M4 20a6 6 0 0112 0M14 7a4 4 0 11-8 0 4 4 0 018 0zM20 20a6 6 0 00-3-5' },
  { path: '/instructor/workflows', labelKey: 'instructor.studio.workflows', icon: 'M4 4h6v6H4zM14 14h6v6h-6zM14 7h3v7M7 10v7h7' },
  { path: '/instructor/ai', labelKey: 'instructor.studio.aiSettings', icon: 'M4 7h16M4 17h16M8 4v6M16 14v6' },
  { path: '/instructor/inbox', labelKey: 'nav.primary.inbox', icon: 'M2.25 13.5h3.86a2.25 2.25 0 012.012 1.244l.256.512a2.25 2.25 0 002.013 1.244h3.218a2.25 2.25 0 002.013-1.244l.256-.512a2.25 2.25 0 012.013-1.244h3.859m-19.5.338V18a2.25 2.25 0 002.25 2.25h15A2.25 2.25 0 0021.75 18v-4.162c0-.224-.034-.447-.1-.661L19.24 5.338a2.25 2.25 0 00-2.15-1.588H6.911a2.25 2.25 0 00-2.15 1.588L2.35 13.177a2.25 2.25 0 00-.1.661z' },
  { path: '/skills', labelKey: 'nav.primary.skillsAndCredentials', icon: 'M3.75 6A2.25 2.25 0 016 3.75h2.25A2.25 2.25 0 0110.5 6v2.25a2.25 2.25 0 01-2.25 2.25H6a2.25 2.25 0 01-2.25-2.25V6zM3.75 15.75A2.25 2.25 0 016 13.5h2.25a2.25 2.25 0 012.25 2.25V18a2.25 2.25 0 01-2.25 2.25H6A2.25 2.25 0 013.75 18v-2.25zM13.5 6a2.25 2.25 0 012.25-2.25H18A2.25 2.25 0 0120.25 6v2.25A2.25 2.25 0 0118 10.5h-2.25a2.25 2.25 0 01-2.25-2.25V6zM13.5 15.75a2.25 2.25 0 012.25-2.25H18a2.25 2.25 0 012.25 2.25V18A2.25 2.25 0 0118 20.25h-2.25A2.25 2.25 0 0113.5 18v-2.25z' },
  { path: '/community', labelKey: 'nav.primary.community', icon: 'M3 6l3 1m0 0l-3 9a5.002 5.002 0 006.001 0M6 7l3 9M6 7l6-2m6 2l3-1m-3 1l-3 9a5.002 5.002 0 006.001 0M18 7l3 9m-3-9l-6-2m0-2v2m0 16V5m0 16H9m3 0h3' },
]

// Parents get the learner navigation plus their oversight entry on top.
const CHILDREN_NAV_ITEM: NavItem = { path: '/guardian', labelKey: 'nav.primary.myChildren', icon: 'M15 19.128a9.38 9.38 0 002.625.372 9.337 9.337 0 004.121-.952 4.125 4.125 0 00-7.533-2.493M15 19.128v-.003c0-1.113-.285-2.16-.786-3.07M15 19.128v.106A12.318 12.318 0 018.624 21c-2.331 0-4.512-.645-6.374-1.766l-.001-.109a6.375 6.375 0 0111.964-3.07M12 6.375a3.375 3.375 0 11-6.75 0 3.375 3.375 0 016.75 0zm8.25 2.25a2.625 2.625 0 11-5.25 0 2.625 2.625 0 015.25 0z' }

const primaryNav = computed<NavItem[]>(() => {
  if (isInstructorMode.value) return isInstructor.value ? INSTRUCTOR_NAV : INSTRUCTOR_NAV.filter(item => ['/instructor/courses', '/instructor/inbox', '/instructor/team'].includes(item.path))
  return isParent.value ? [CHILDREN_NAV_ITEM, ...LEARNER_NAV] : LEARNER_NAV
})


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
type SectionKey = 'tutoring' | 'classrooms'

const sectionsSetting = useSetting<Record<string, boolean>>('ui.sidebar_sections')
const sectionState = computed<Record<string, boolean>>(() => ({
  tutoring: true,
  classrooms: true,
  ...(sectionsSetting.ref.value ?? {}),
}))

function toggleSection(key: SectionKey) {
  const next = { ...sectionState.value, [key]: !sectionState.value[key] }
  void sectionsSetting.set(next)
}

const isSectionOpen = (key: SectionKey) => sectionState.value[key] !== false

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
</script>

<template>
  <aside
    :class="[
      'sb-root',
      collapsed ? 'sb-root--collapsed' : 'sb-root--expanded',
    ]"
  >
    <!-- Scrollable nav area -->
    <nav class="sb-nav">

      <!-- ═══════════════════════════════════════ -->
      <!-- Primary nav — flat items                -->
      <!-- ═══════════════════════════════════════ -->
      <div class="sb-group">
        <button
          v-for="item in primaryNav"
          :key="item.path"
          :class="['sb-item pressable selection-indicator', { 'sb-item--active': isActive(item.path) }]"
          :aria-current="isActive(item.path) ? 'page' : undefined"
          :title="collapsed ? (item.label ?? (item.labelKey ? $t(item.labelKey) : '')) : undefined"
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
          <span class="sb-label">{{ item.label ?? (item.labelKey ? $t(item.labelKey) : '') }}</span>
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
      </div>

      <div class="sb-separator" />

      <!-- ═══════════════════════════════════════ -->
      <!-- Live Tutoring — collapsible previews    -->
      <!-- ═══════════════════════════════════════ -->
      <div class="sb-group">
        <!-- Collapsed: icon-only -->
        <button
          v-if="collapsed"
          :class="['sb-item pressable selection-indicator', { 'sb-item--active': isActive('/tutoring') }]"
          :aria-current="isActive('/tutoring') ? 'page' : undefined"
          :title="$t('nav.sections.liveTutoring')"
          @click="navigate('/tutoring')"
        >
          <svg class="sb-icon" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75">
            <path stroke-linecap="round" stroke-linejoin="round" d="M15 10l4.553-2.276A1 1 0 0121 8.618v6.764a1 1 0 01-1.447.894L15 14M5 18h8a2 2 0 002-2V8a2 2 0 00-2-2H5a2 2 0 00-2 2v8a2 2 0 002 2z" />
          </svg>
          <div class="sb-tooltip">{{ $t('nav.sections.liveTutoring') }}</div>
        </button>

        <!-- Expanded: section header + chevron -->
        <div v-if="!collapsed" class="sb-section-header">
          <button class="sb-section-title pressable" @click="navigate('/tutoring')">{{ $t('nav.sections.liveTutoring') }}</button>
          <button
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
                {{ $t('nav.sections.viewAllSessions') }}
                <svg class="h-3 w-3" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2.5"><path stroke-linecap="round" stroke-linejoin="round" d="M9 5l7 7-7 7" /></svg>
              </button>
            </template>
            <p v-else class="sb-empty-hint">{{ $t('nav.sections.noSessions') }}</p>
          </div>
        </Transition>
      </div>

      <div class="sb-separator" />

      <!-- ═══════════════════════════════════════ -->
      <!-- Classrooms — collapsible previews       -->
      <!-- ═══════════════════════════════════════ -->
      <div class="sb-group">
        <!-- Collapsed: icon-only -->
        <button
          v-if="collapsed"
          :class="['sb-item pressable selection-indicator', { 'sb-item--active': isActive('/classrooms') }]"
          :aria-current="isActive('/classrooms') ? 'page' : undefined"
          :title="$t('nav.sections.classrooms')"
          @click="navigate('/classrooms')"
        >
          <svg class="sb-icon" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75">
            <path stroke-linecap="round" stroke-linejoin="round" d="M18 18.72a9.094 9.094 0 003.741-.479 3 3 0 00-4.682-2.72m.94 3.198l.001.031c0 .225-.012.447-.037.666A11.944 11.944 0 0112 21c-2.17 0-4.207-.576-5.963-1.584A6.062 6.062 0 016 18.719m12 0a5.971 5.971 0 00-.941-3.197m0 0A5.995 5.995 0 0012 12.75a5.995 5.995 0 00-5.058 2.772m0 0a3 3 0 00-4.681 2.72 8.986 8.986 0 003.74.477m.94-3.197a5.971 5.971 0 00-.94 3.197M15 6.75a3 3 0 11-6 0 3 3 0 016 0zm6 3a2.25 2.25 0 11-4.5 0 2.25 2.25 0 014.5 0zm-13.5 0a2.25 2.25 0 11-4.5 0 2.25 2.25 0 014.5 0z" />
          </svg>
          <div class="sb-tooltip">{{ $t('nav.sections.classrooms') }}</div>
        </button>

        <!-- Expanded: section header + chevron -->
        <div v-if="!collapsed" class="sb-section-header">
          <button class="sb-section-title pressable" @click="navigate('/classrooms')">{{ $t('nav.sections.classrooms') }}</button>
          <button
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
                @click="navigate(`/classrooms/${classroom.id}`)"
              >
                <div class="sb-avatar sb-avatar--classroom">{{ classroom.initial }}</div>
                <div class="min-w-0 flex-1 sb-preview-title-slot">
                  <TickerText class="sb-preview-title" :text="classroom.name" />
                  <span class="sb-preview-meta">{{ $t('nav.sections.memberCount', { count: classroom.member_count ?? 0 }, classroom.member_count ?? 0) }}</span>
                </div>
              </button>
              <button class="sb-view-all" @click="navigate('/classrooms')">
                {{ $t('nav.sections.viewAllClassrooms') }}
                <svg class="h-3 w-3" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2.5"><path stroke-linecap="round" stroke-linejoin="round" d="M9 5l7 7-7 7" /></svg>
              </button>
            </template>
            <p v-else class="sb-empty-hint">{{ $t('nav.sections.noClassrooms') }}</p>
          </div>
        </Transition>
      </div>

    </nav>

    <!-- Skill Graph widget -->
    <!-- Collapsed: icon-only with tooltip -->
    <div v-if="collapsed" class="sb-skill-graph-collapsed">
      <button class="sb-item pressable" :title="$t('nav.sections.skillGraph')" @click="navigate('/skills')">
        <svg class="sb-icon" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75">
          <path stroke-linecap="round" stroke-linejoin="round" d="M3.75 6A2.25 2.25 0 016 3.75h2.25A2.25 2.25 0 0110.5 6v2.25a2.25 2.25 0 01-2.25 2.25H6a2.25 2.25 0 01-2.25-2.25V6zM3.75 15.75A2.25 2.25 0 016 13.5h2.25a2.25 2.25 0 012.25 2.25V18a2.25 2.25 0 01-2.25 2.25H6A2.25 2.25 0 013.75 18v-2.25zM13.5 6a2.25 2.25 0 012.25-2.25H18A2.25 2.25 0 0120.25 6v2.25A2.25 2.25 0 0118 10.5h-2.25a2.25 2.25 0 01-2.25-2.25V6zM13.5 15.75a2.25 2.25 0 012.25-2.25H18a2.25 2.25 0 012.25 2.25V18A2.25 2.25 0 0118 20.25h-2.25A2.25 2.25 0 0113.5 18v-2.25z" />
        </svg>
      </button>
    </div>
    <!-- Expanded: full skill graph widget -->
    <div v-else class="sb-skill-graph">
      <SidebarSkillGraph />
    </div>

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
   YouTube-style: rounded-lg, 10px radius,
   icon 20px, label 14px/500
   ═══════════════════════════════════════════ */

.sb-item {
  position: relative;
  display: flex;
  align-items: center;
  gap: 0.75rem;
  width: 100%;
  padding: 0.5rem 0.75rem;
  border: none;
  border-radius: 0.625rem;               /* 10px — YouTube uses this */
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

.sb-item:hover {
  background: var(--app-muted);
  color: var(--app-foreground);
}

.sb-item--active {
  color: var(--app-foreground);
  font-weight: 600;
}

.sb-icon {
  width: 1.25rem;                         /* 20px uniform */
  height: 1.25rem;
  flex-shrink: 0;
}

.sb-label {
  white-space: nowrap;
  transition: opacity var(--transition-slow), width var(--transition-slow);
}

.sb-root--collapsed .sb-label {
  opacity: 0;
  width: 0;
  overflow: hidden;
}

/* ═══════════════════════════════════════════
   Section headers (Tutoring, Classrooms)
   Lighter, lowercase — doesn't compete
   with nav items
   ═══════════════════════════════════════════ */

.sb-section-header {
  display: flex;
  align-items: center;
  padding: 0.375rem 0.75rem 0.25rem;
}

.sb-section-title {
  flex: 1;
  font-size: 0.6875rem;                  /* 11px */
  font-weight: 600;
  letter-spacing: 0.04em;
  text-transform: uppercase;
  color: var(--app-muted-foreground);
  opacity: 0.7;
  background: none;
  border: none;
  cursor: pointer;
  text-align: start;
  padding: 0;
}

.sb-section-title:hover { opacity: 1; }

.sb-section-chevron {
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 0.125rem;
  border-radius: 0.25rem;
  background: none;
  border: none;
  color: var(--app-muted-foreground);
  opacity: 0.5;
  cursor: pointer;
}

.sb-section-chevron:hover {
  background: var(--app-muted);
  opacity: 0.8;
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

.sb-preview-card:hover {
  background: color-mix(in srgb, var(--app-muted) 50%, transparent);
}

.sb-avatar {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 1.5rem;
  height: 1.5rem;
  border-radius: 50%;
  background: linear-gradient(135deg, var(--app-primary), var(--app-accent));
  color: #fff;
  font-size: 0.5rem;
  font-weight: 700;
  flex-shrink: 0;
}

.sb-avatar--classroom {
  border-radius: 0.375rem;
  background: linear-gradient(135deg, var(--app-accent), var(--app-primary));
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

.sb-preview-card:hover :deep(.sb-preview-title) {
  color: var(--app-primary);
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
  color: var(--app-primary);
  opacity: 0.7;
  background: none;
  border: none;
  cursor: pointer;
  transition: gap var(--duration-fast), opacity var(--duration-fast);
}

.sb-view-all:hover {
  gap: 0.4rem;
  opacity: 1;
}

.sb-empty-hint {
  font-size: 0.75rem;
  color: var(--app-muted-foreground);
  opacity: 0.6;
  padding: 0.25rem 0.5rem;
  margin: 0;
}

/* ═══════════════════════════════════════════
   Collapsed tooltip
   ═══════════════════════════════════════════ */

.sb-tooltip {
  position: absolute;
  inset-inline-start: 100%;
  top: 50%;
  transform: translateY(-50%);
  margin-inline-start: 0.625rem;
  padding: 0.3rem 0.625rem;
  font-size: 0.75rem;
  font-weight: 500;
  white-space: nowrap;
  color: var(--app-background);
  background: var(--app-foreground);
  border-radius: 0.375rem;
  box-shadow: 0 4px 12px rgb(0 0 0 / 0.15);
  z-index: 70;
  pointer-events: none;
  opacity: 0;
  transition: opacity var(--duration-fast);
}

.sb-item:hover .sb-tooltip { opacity: 1; }

/* ═══════════════════════════════════════════
   Skill Graph widget
   ═══════════════════════════════════════════ */

.sb-skill-graph {
  flex: none;
  overflow-x: hidden;
  overflow-y: auto;
  border-top: 1px solid var(--app-border);
  padding: 0.5rem;
  /* Room for the graph, its caption and a few fields; the nav above keeps the rest. */
  max-height: min(27rem, 60%);
  opacity: 1;
}

.sb-skill-graph-collapsed {
  border-top: 1px solid var(--app-border);
  padding: 0.25rem 0.5rem;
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

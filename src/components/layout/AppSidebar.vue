<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import SidebarSkillGraph from '@/components/layout/SidebarSkillGraph.vue'
import WorkspaceIcon from '@/components/workspaces/WorkspaceIcon.vue'
import { useSetting } from '@/composables/useSettings'
import { isDestinationActive, useNavigationLayout, type NavDestination } from '@/composables/useNavigationLayout'
import { useLivePendingCounts, useWorkspacePending } from '@/composables/useWorkspacePending'
import { ADD_WORKSPACE_ICON, WORKSPACE_IDS, WORKSPACES, type WorkspaceId } from '@/workspaces/registry'

defineProps<{ collapsed: boolean }>()
const router = useRouter()
const route = useRoute()

const { current, added, open, menuFor, startPath, desktopLayout, hasHiddenMenu } = useNavigationLayout()
const menu = computed(() => menuFor(current.value))
// Learn alone needs no heading: its menu is the whole sidebar.
const headed = computed(() => added.value.length > 1)
const canAdd = computed(() => added.value.length < WORKSPACE_IDS.length)
const showSkillGraph = computed(() => current.value === 'learn' && !desktopLayout.value.hideGraph)

const { counts } = useWorkspacePending()
useLivePendingCounts(() => route.path)
const familyStart = useSetting<'planner' | 'notebooks'>('guardian.start_screen')

const isActive = (item: NavDestination) =>
  isDestinationActive(item, route, menu.value, familyStart.ref.value === 'planner' ? 'planner' : 'notebooks')
const isAt = (path: string) => route.path === path || route.path.startsWith(`${path}/`)
const countOf = (item: NavDestination) =>
  item.id === 'instructor-inbox' ? counts.value.teach : item.id === 'guardian-children' ? counts.value.family : 0

function navigate(path: string) {
  void router.push(path)
}
function openWorkspace(ws: WorkspaceId) {
  open(ws)
  navigate(startPath(ws))
}

// Whether the skill graph at the foot is unfolded (`ui.sidebar_sections`, which
// follows the person across devices).
const sectionsSetting = useSetting<Record<string, boolean>>('ui.sidebar_sections')
const graphOpen = computed(() => sectionsSetting.ref.value?.skill_graph !== false)
function toggleGraph() {
  void sectionsSetting.set({ ...sectionsSetting.ref.value, skill_graph: !graphOpen.value })
  void nextTick(updateNavMore)
}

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
// The menu's contents change its height without resizing it.
watch([menu, added, graphOpen], () => void nextTick(updateNavMore), { flush: 'post' })
</script>

<template>
  <aside
    :class="[
      'sb-root',
      collapsed ? 'sb-root--collapsed' : 'sb-root--expanded',
    ]"
  >
    <nav ref="navEl" class="sb-nav" :class="{ 'sb-nav--more': navMore }" :aria-label="$t('workspaces.menuLabel')" @scroll.passive="updateNavMore">
      <div class="sb-group">
        <template v-for="ws in added" :key="ws">
          <button
            v-if="headed"
            type="button"
            :class="['sb-item sb-workspace pressable', { 'sb-workspace--open': ws === current }]"
            :aria-expanded="ws === current"
            :title="collapsed ? $t(WORKSPACES[ws].nameKey) : undefined"
            :data-tour="`workspace-${ws}`"
            :data-testid="`sidebar-workspace-${ws}`"
            @click="openWorkspace(ws)"
          >
            <WorkspaceIcon :id="ws" class="sb-icon" />
            <span class="sb-label">{{ $t(WORKSPACES[ws].nameKey) }}</span>
            <template v-if="!collapsed">
              <span v-if="ws !== current && counts[ws]" class="sb-count ms-auto" :aria-label="$t('workspaces.waiting', { count: counts[ws] }, counts[ws])">{{ counts[ws] }}</span>
              <svg :class="['sb-chevron', { 'ms-auto': ws === current || !counts[ws], 'sb-chevron--closed': ws !== current }]" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2.5" aria-hidden="true">
                <path stroke-linecap="round" stroke-linejoin="round" d="M19 9l-7 7-7-7" />
              </svg>
            </template>
          </button>
          <div v-if="ws === current" class="sb-menu" :class="{ 'sb-menu--indented': headed && !collapsed }">
            <button
              v-for="item in menu"
              :key="item.id"
              type="button"
              :data-tour="`nav-${item.id}`"
              :class="['sb-item pressable', { 'sb-item--active': isActive(item) }]"
              :aria-current="isActive(item) ? 'page' : undefined"
              :title="collapsed ? $t(item.labelKey) : undefined"
              @click="navigate(item.path)"
            >
              <svg class="sb-icon" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75" aria-hidden="true">
                <path v-if="item.icon" stroke-linecap="round" stroke-linejoin="round" :d="item.icon" />
                <template v-else>
                  <circle cx="12" cy="12" r="8.25" />
                  <circle cx="12" cy="12" r="4.5" />
                  <circle cx="12" cy="12" r="0.75" fill="currentColor" />
                </template>
              </svg>
              <span class="sb-label">{{ $t(item.labelKey) }}</span>
              <span v-if="countOf(item) && !collapsed" class="sb-count ms-auto" :data-testid="`sidebar-count-${item.id}`">{{ countOf(item) }}</span>
            </button>
            <button
              v-if="hasHiddenMenu"
              type="button"
              :class="['sb-item pressable', { 'sb-item--active': isAt('/more') }]"
              :aria-current="isAt('/more') ? 'page' : undefined"
              :title="collapsed ? $t('nav.more.hiddenSidebarTitle') : undefined"
              data-testid="sidebar-more-link"
              @click="navigate('/more')"
            >
              <svg class="sb-icon" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75" aria-hidden="true">
                <path stroke-linecap="round" stroke-linejoin="round" d="M4 6h16M4 12h16M4 18h16" />
              </svg>
              <span class="sb-label">{{ $t('nav.more.hiddenSidebarTitle') }}</span>
            </button>
          </div>
        </template>
      </div>
      <template v-if="canAdd">
        <div class="sb-separator" />
        <button
          type="button"
          class="sb-item pressable"
          :title="collapsed ? $t('workspaces.add') : undefined"
          data-tour="add-workspace"
          data-testid="sidebar-add-workspace"
          @click="navigate('/settings/workspaces')"
        >
          <svg class="sb-icon" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75" aria-hidden="true">
            <path stroke-linecap="round" stroke-linejoin="round" :d="ADD_WORKSPACE_ICON" />
          </svg>
          <span class="sb-label">{{ $t('workspaces.add') }}</span>
        </button>
      </template>
    </nav>

    <!-- Skill graph, pinned to the foot: the nav above scrolls, this never does. -->
    <div v-if="showSkillGraph && collapsed" class="sb-skill-graph-collapsed" data-tour="skill-graph">
      <button :class="['sb-item pressable', { 'sb-item--active': isAt('/skills') }]" :aria-current="isAt('/skills') ? 'page' : undefined" :title="$t('nav.sections.skillGraph')" @click="navigate('/skills')">
        <svg class="sb-icon" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75">
          <path stroke-linecap="round" stroke-linejoin="round" d="M3.75 6A2.25 2.25 0 016 3.75h2.25A2.25 2.25 0 0110.5 6v2.25a2.25 2.25 0 01-2.25 2.25H6a2.25 2.25 0 01-2.25-2.25V6zM3.75 15.75A2.25 2.25 0 016 13.5h2.25a2.25 2.25 0 012.25 2.25V18a2.25 2.25 0 01-2.25 2.25H6A2.25 2.25 0 013.75 18v-2.25zM13.5 6a2.25 2.25 0 012.25-2.25H18A2.25 2.25 0 0120.25 6v2.25A2.25 2.25 0 0118 10.5h-2.25a2.25 2.25 0 01-2.25-2.25V6zM13.5 15.75a2.25 2.25 0 012.25-2.25H18a2.25 2.25 0 012.25 2.25V18A2.25 2.25 0 0118 20.25h-2.25A2.25 2.25 0 0113.5 18v-2.25z" />
        </svg>
      </button>
    </div>
    <section v-else-if="showSkillGraph" class="sb-pinned" data-tour="skill-graph" :aria-label="$t('nav.sections.skillGraph')">
      <div :class="['sb-graph-controls', { 'sb-graph-controls--open': graphOpen }]">
        <button
          class="sb-section-chevron pressable"
          :aria-label="$t('nav.sections.skillGraph')"
          :aria-expanded="graphOpen"
          aria-controls="sb-skill-graph"
          data-testid="sidebar-skill-graph-fold"
          @click.stop="toggleGraph()"
        >
          <svg :class="['h-3.5 w-3.5 transition-transform duration-(--duration-base) ease-(--ease-settle)', graphOpen ? '' : 'rotate-180']" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2.5">
            <path stroke-linecap="round" stroke-linejoin="round" d="M19 9l-7 7-7-7" />
          </svg>
        </button>
      </div>
      <div v-if="graphOpen" id="sb-skill-graph" class="sb-skill-graph">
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
.sb-section-chevron:is(:hover, :focus-visible) {
  background: color-mix(in srgb, var(--app-primary) 16%, transparent);
  color: var(--app-primary-ink);
}

.sb-item--active .sb-icon,
.sb-item--active:is(:hover, :focus-visible) .sb-icon {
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

.sb-workspace--open { color: var(--app-foreground); font-weight: 600; }
.sb-workspace:is(:hover, :focus-visible) .sb-icon { background: color-mix(in srgb, currentColor 14%, transparent); }

.sb-chevron {
  width: 0.875rem;
  height: 0.875rem;
  flex: none;
  margin-inline-end: 0.25rem;
  transition: rotate var(--duration-base) var(--ease-settle);
}
.sb-chevron--closed { rotate: -90deg; }
:dir(rtl) .sb-chevron--closed { rotate: 90deg; }

.sb-count {
  border-radius: 9999px;
  background: var(--app-error);
  padding-inline: 0.375rem;
  color: #fff;
  font-size: 0.625rem;
  font-weight: 700;
  line-height: 1rem;
}

.sb-menu { display: flex; flex-direction: column; gap: 0.0625rem; }
.sb-menu--indented {
  margin-block-end: 0.5rem;
  margin-inline-start: 0.875rem;
  border-inline-start: 1px solid var(--app-border);
  padding-inline-start: 0.5rem;
}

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
</style>

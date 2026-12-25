<script setup lang="ts">
import { ref, computed, onBeforeUnmount, onMounted, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'

import { useGoals } from '@/composables/useGoals'
import { useLocalApi } from '@/composables/useLocalApi'
import { useSettings } from '@/composables/useSettings'
import { onProfileLocked } from '@/composables/useProfiles'
import { useAssessment } from '@/composables/useAssessment'
import { ALL_LEARNING_WORKSPACE_ID, useWorkspaces } from '@/composables/useWorkspaces'
import { AppButton, AppModal, EmptyState, AppSpinner, MotionList } from '@/components/ui'
import WorkspaceSwitcherBar from '@/components/workspaces/WorkspaceSwitcherBar.vue'
import LearningPathView from '@/components/skills/LearningPathView.vue'
import BloomSteps from '@/components/skills/BloomSteps.vue'
import GoalBadge from '@/components/goals/GoalBadge.vue'
import GoalBadgePicker from '@/components/goals/GoalBadgePicker.vue'
import { resolveGoalBadge } from '@/utils/goalBadge'
import GoalsSection from '@/components/goals/GoalsSection.vue'
import KnownSkillsSection from '@/components/goals/KnownSkillsSection.vue'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { useLearnerAge } from '@/composables/useLearnerAge'
import { useChatOfferList } from '@/composables/useChatOffers'
import { useSkillBloom } from '@/composables/useSkillBloom'
import { useOpportunities } from '@/composables/useOpportunities'
import type { LearningPath, Goal, GoalAssessmentStep } from '@/types'

const router = useRouter()
const route = useRoute()
const { t } = useI18n()
const { invoke } = useLocalApi()
const { goals, removeGoal, pathFor } = useGoals()
const { planGoal } = useAssessment()
const bloom = useSkillBloom()
const openings = useOpportunities()

/** The local copy behind an opening's goal, for its organisation and gap link. */
function openingOf(goal: Goal) {
  return openings.forGoal(goal)
}
const {
  activeWorkspaceId,
  activeWorkspace,
  switchWorkspace,
  includesGoal,
} = useWorkspaces()

const visibleGoals = computed(() => goals.value.filter((g) => includesGoal(g.id)))
const workspaceActionError = ref<string | null>(null)

// Offer each visible goal to chat. Offering attaches and sends nothing.
useChatOfferList(
  computed(() => visibleGoals.value.map((g) => ({ kind: 'goal' as const, course_id: '', element_id: g.id, label: g.label }))),
)

/** Turn a goal plan into a skill_id -> step map for LearningPathView. */
function assessMap(steps: GoalAssessmentStep[]): Record<string, GoalAssessmentStep> {
  const m: Record<string, GoalAssessmentStep> = {}
  for (const s of steps) m[s.skill_id] = s
  return m
}

const loading = ref(true)
// The spinner covers only the first load; later refreshes keep the cards on
// screen so a removal or an addition shows as the list changing.
const loaded = ref(false)
const paths = ref<Record<string, LearningPath>>({})
const combined = ref<LearningPath | null>(null)
// Per-skill assessability, keyed the same way as `paths`. `combinedAssess`
// covers the combined view. Populated alongside the paths, best-effort — a
// failed plan lookup just means no Assess button, never a broken page.
const assess = ref<Record<string, Record<string, GoalAssessmentStep>>>({})
const combinedAssess = ref<Record<string, GoalAssessmentStep>>({})
// Set of expanded goal ids — each card opens/closes independently.
const expanded = ref<Set<string>>(new Set())
const showCombined = ref(false)

function isExpanded(id: string): boolean {
  return expanded.value.has(id)
}
function toggleExpand(id: string): void {
  if (expanded.value.has(id)) expanded.value.delete(id)
  else expanded.value.add(id)
}

let loadSeq = 0

async function loadAll() {
  const seq = ++loadSeq
  loading.value = true
  try {
    const activeGoals = visibleGoals.value
    if (activeGoals.length <= 1) showCombined.value = false

    const entries = await Promise.all(
      activeGoals.map(async (g) => [g.id, await pathFor(g).catch(() => null)] as const),
    )
    if (seq !== loadSeq) return
    const map: Record<string, LearningPath> = {}
    for (const [id, p] of entries) if (p) map[id] = p
    paths.value = map

    const allGoalSkills = [...new Set(activeGoals.flatMap((g) => g.goal_skill_ids))]
    const nextCombined =
      allGoalSkills.length > 0
        ? await invoke<LearningPath>('compute_learning_path', { goalSkillIds: allGoalSkills }).catch(() => null)
        : null
    if (seq !== loadSeq) return
    combined.value = nextCombined

    // Assessability per goal, and for the combined view. Best-effort: the
    // paths already rendered, and a plan failure must not blank the page.
    const assessEntries = await Promise.all(
      activeGoals.map(
        async (g) =>
          [g.id, await planGoal(g.goal_skill_ids).catch(() => null)] as const,
      ),
    )
    if (seq !== loadSeq) return
    const am: Record<string, Record<string, GoalAssessmentStep>> = {}
    for (const [id, plan] of assessEntries) if (plan) am[id] = assessMap(plan.steps)
    assess.value = am

    const combinedPlan =
      allGoalSkills.length > 0 ? await planGoal(allGoalSkills).catch(() => null) : null
    if (seq !== loadSeq) return
    combinedAssess.value = combinedPlan ? assessMap(combinedPlan.steps) : {}
  } finally {
    if (seq === loadSeq) {
      loading.value = false
      loaded.value = true
    }
  }
}

watch(activeWorkspaceId, () => {
  workspaceActionError.value = null
  if (loaded.value) void loadAll()
})

async function showAllLearning() {
  workspaceActionError.value = null
  try {
    await switchWorkspace(ALL_LEARNING_WORKSPACE_ID)
  } catch {
    workspaceActionError.value = t('settings.workspaces.actionError')
  }
}

onMounted(async () => {
  if (route.query.add === '1') {
    openGoals()
    const { add: _add, ...query } = route.query
    await router.replace({ path: route.path, query, hash: route.hash })
  }
  await useSettings().initialize()
  if (goals.value.some((g) => g.kind === 'opportunity')) void openings.load().catch(() => undefined)
  await loadAll()
})

function nextStep(p: LearningPath | undefined): string | null {
  return p?.steps.find((s) => s.status === 'available')?.name ?? null
}

// One confirmation line per change, for removals and for claimed skills.
const notice = ref('')

async function onRemove(goal: Goal) {
  await removeGoal(goal.id)
  notice.value = t('goals.index.goalRemoved', { label: goal.label })
  await loadAll()
}

// ---- Goals and what you know (the onboarding sections) -------------------
// Two independent dialogs: goals save as they are added or removed, and the
// baseline claims only the skills picked, so either changes without the other.
const { age, young, ready: ageReady } = useLearnerAge()
const { refreshAccountStatus } = useAccountStatus()
const showGoals = ref(false)
const showKnown = ref(false)
const known = ref<InstanceType<typeof KnownSkillsSection> | null>(null)
const knownCount = computed(() => known.value?.skillCount ?? 0)
const knownClaiming = computed(() => known.value?.claiming ?? false)

function ensureAge() {
  if (!ageReady.value) void refreshAccountStatus()
}

function openGoals() {
  notice.value = ''
  ensureAge()
  showGoals.value = true
}

async function closeGoals() {
  showGoals.value = false
  await loadAll()
}

function openKnown() {
  notice.value = ''
  ensureAge()
  showKnown.value = true
}

function closeKnown() {
  if (!knownClaiming.value) showKnown.value = false
}

async function saveKnown() {
  const claimed = await known.value?.claim()
  if (claimed === null || claimed === undefined) return
  showKnown.value = false
  notice.value = t('goals.index.skillsClaimed', { count: claimed }, claimed)
  await loadAll()
}

// Another profile's dialogs never stay open over this one.
const removeLockListener = onProfileLocked(() => {
  showGoals.value = false
  showKnown.value = false
  notice.value = ''
})
onBeforeUnmount(removeLockListener)
</script>

<template>
  <div>
    <div class="mb-6 flex flex-wrap items-end justify-between gap-4">
      <div class="phone:hidden">
        <h1 class="page-title">{{ $t('goals.index.title') }}</h1>
        <p class="mt-1 text-sm text-muted-foreground">
          {{ $t('goals.index.subtitle') }}
        </p>
      </div>
      <div class="flex min-w-0 flex-wrap items-center gap-2 max-md:grid max-md:w-full max-md:grid-cols-2">
        <AppButton
          variant="outline"
          size="sm"
          class="touch-hit md:hidden!"
          data-testid="goals-open-skills"
          @click="router.push('/skills')"
        >
          {{ $t('nav.goalsBar.openSkills') }}
        </AppButton>
        <AppButton
          v-if="visibleGoals.length > 1"
          variant="outline"
          size="sm"
          class="touch-hit"
          @click="showCombined = !showCombined"
        >
          {{ showCombined ? $t('goals.index.perGoal') : $t('goals.index.combinedPath') }}
        </AppButton>
        <AppButton variant="outline" size="sm" class="touch-hit" data-testid="update-known" @click="openKnown">
          {{ $t('goals.index.updateKnown') }}
        </AppButton>
        <AppButton size="sm" class="touch-hit max-md:order-first" data-testid="add-goal" @click="openGoals">
          {{ goals.length ? $t('goals.index.editGoals') : $t('goals.index.addGoal') }}
        </AppButton>
      </div>
    </div>

    <WorkspaceSwitcherBar
      test-id-prefix="goals"
      :shown="visibleGoals.length"
      :total="goals.length"
    />
    <p v-if="workspaceActionError" role="alert" class="mb-4 text-xs text-destructive">
      {{ workspaceActionError }}
    </p>

    <p role="status" class="text-sm text-muted-foreground" :class="notice ? '-mt-2 mb-4' : 'sr-only'">
      <Transition name="motion-fade"><span v-if="notice">{{ notice }}</span></Transition>
    </p>

    <div v-if="loading && !loaded" class="flex justify-center py-16">
      <AppSpinner size="lg" :label="$t('goals.index.chartingPaths')" />
    </div>

    <EmptyState
      v-else-if="goals.length === 0"
      illustration="goal"
      :title="$t('goals.index.emptyTitle')"
      :description="$t('goals.index.emptyDescription')"
    >
      <template #action>
        <div class="flex flex-wrap justify-center gap-2">
          <AppButton data-testid="add-goal-empty" @click="openGoals">{{ $t('goals.index.addGoal') }}</AppButton>
          <AppButton variant="outline" @click="router.push('/skills')">{{ $t('goals.index.browseSkills') }}</AppButton>
        </div>
      </template>
    </EmptyState>

    <EmptyState
      v-else-if="visibleGoals.length === 0 && activeWorkspace"
      illustration="goal"
      data-testid="goals-workspace-empty"
      :title="$t('settings.workspaces.filteredEmptyGoalsTitle', { workspace: activeWorkspace.name })"
      :description="$t('settings.workspaces.filteredEmptyGoalsBody')"
    >
      <template #action>
        <div class="flex flex-wrap justify-center gap-2">
          <AppButton data-testid="goals-workspace-show-all" @click="showAllLearning">
            {{ $t('settings.workspaces.switchAllLearning') }}
          </AppButton>
          <AppButton variant="outline" @click="router.push('/settings/personalization?group=workspaces')">
            {{ $t('settings.workspaces.manageItems') }}
          </AppButton>
        </div>
      </template>
    </EmptyState>

    <!-- Combined path -->
    <div v-else-if="showCombined && combined" class="card p-5">
      <div class="mb-4 flex items-center justify-between">
        <h2 class="text-base font-semibold text-foreground">{{ $t('goals.index.combinedPath') }}</h2>
        <span class="text-xs text-muted-foreground">
          {{ $t('goals.index.skillsAcrossGoals', { earned: combined.earned_count, total: combined.total, goals: visibleGoals.length }) }}
        </span>
      </div>
      <LearningPathView :path="combined" :assess="combinedAssess" />
    </div>

    <!-- Per-goal paths -->
    <MotionList
      v-else
      appear
      class="grid grid-cols-1 items-start gap-3 xl:grid-cols-2"
      data-goal-grid
    >
      <div v-for="t in visibleGoals" :key="t.id" class="card flex min-w-0 flex-col" data-goal-card>
        <button
          type="button"
          class="pressable group flex w-full min-w-0 items-center gap-3 rounded-xl p-3 text-start *:pointer-events-none"
          :aria-expanded="isExpanded(t.id)"
          @click="toggleExpand(t.id)"
        >
          <GoalBadge :badge="resolveGoalBadge(t.id, t.badge)" class="size-16 shrink-0" />
          <span class="block min-w-0 flex-1">
            <span v-if="t.kind === 'opportunity'" class="mb-0.5 flex min-w-0 items-center gap-2 text-[11px] text-muted-foreground" data-goal-opening>
              <span class="truncate">{{ $t('opportunities.goal.fromOpening') }}</span>
              <span v-if="t.closed_at || openingOf(t)?.closed_at" class="badge badge-secondary shrink-0">{{ $t('opportunities.page.closedBadge') }}</span>
            </span>
            <span class="block truncate text-sm font-semibold text-foreground group-hover:text-primary">{{ t.label }}</span>
            <span class="mt-0.5 block text-xs text-muted-foreground">
              {{ $t('goals.index.skillsCount', { earned: paths[t.id]?.earned_count ?? 0, total: paths[t.id]?.total ?? t.goal_skill_ids.length }) }}
            </span>
            <span v-if="t.goal_skill_ids[0] && bloom.known(t.goal_skill_ids[0])" class="mt-1 block">
              <span class="block truncate text-[11px] text-muted-foreground">
                {{ t.goal_skill_ids.length > 1
                  ? $t('goals.index.goalSkillMore', { name: bloom.name(t.goal_skill_ids[0]), count: t.goal_skill_ids.length - 1 })
                  : $t('goals.index.goalSkill', { name: bloom.name(t.goal_skill_ids[0]) }) }}
              </span>
              <BloomSteps aim-marker="highlight" :earned="bloom.earned(t.goal_skill_ids[0])" :aim="bloom.aim(t.goal_skill_ids[0])" />
            </span>
            <span v-if="nextStep(paths[t.id])" class="mt-1 block truncate text-xs text-primary">
              {{ $t('goals.index.nextStep', { name: nextStep(paths[t.id]) }) }}
            </span>
            <span v-else-if="paths[t.id] && paths[t.id]!.earned_count === paths[t.id]!.total" class="mt-1 block text-xs text-success-text">
              {{ $t('goals.index.allCleared') }}
            </span>
          </span>
          <span class="sr-only">{{ isExpanded(t.id) ? $t('goals.index.hidePath') : $t('goals.index.viewPath') }}</span>
          <svg viewBox="0 0 20 20" class="size-5 shrink-0 text-muted-foreground" :class="{ 'rotate-180': isExpanded(t.id) }" aria-hidden="true">
            <path d="m5 8 5 5 5-5" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.5" />
          </svg>
        </button>

        <div v-if="isExpanded(t.id) || openingOf(t)" class="flex flex-wrap items-center gap-x-3 px-3 pb-2">
          <GoalBadgePicker v-if="isExpanded(t.id)" :goal-id="t.id" />
          <AppButton
            v-if="openingOf(t)"
            variant="outline"
            size="sm"
            class="touch-hit"
            data-testid="goal-opening-gap"
            @click="router.push(`/opportunities/${encodeURIComponent(openingOf(t)!.id)}/gap`)"
          >
            {{ $t('opportunities.goal.gap') }}
          </AppButton>
          <button
            v-if="isExpanded(t.id)"
            type="button"
            class="touch-hit min-h-11 px-1 text-xs text-muted-foreground hover:text-destructive"
            @click="onRemove(t)"
          >
            {{ $t('common.actions.remove') }}
          </button>
        </div>

        <div v-if="isExpanded(t.id) && paths[t.id]" class="border-t border-border p-3">
          <LearningPathView :path="paths[t.id]!" :assess="assess[t.id]" />
        </div>
      </div>
    </MotionList>

    <!-- Goals: the onboarding goals section; each change saves at once -->
    <AppModal
      :open="showGoals"
      :title="$t('goals.index.editGoals')"
      max-width="34rem"
      phone-sheet
      @close="closeGoals"
    >
      <GoalsSection v-if="ageReady" :young="young" :age="age" plain />
      <p v-else role="status" class="text-sm text-muted-foreground">{{ $t('common.actions.loading') }}</p>
      <template #footer>
        <div class="flex justify-end">
          <AppButton class="min-h-11" data-testid="add-goal-done" @click="closeGoals">{{ $t('goals.index.done') }}</AppButton>
        </div>
      </template>
    </AppModal>

    <!-- What you already know: the onboarding skills section; claims on Save -->
    <AppModal
      :open="showKnown"
      :title="$t('goals.index.updateKnown')"
      max-width="34rem"
      phone-sheet
      @close="closeKnown"
    >
      <KnownSkillsSection v-if="ageReady" ref="known" :young="young" plain />
      <p v-else role="status" class="text-sm text-muted-foreground">{{ $t('common.actions.loading') }}</p>
      <template #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <AppButton variant="outline" class="min-h-11" :disabled="knownClaiming" @click="closeKnown">
            {{ $t('common.actions.cancel') }}
          </AppButton>
          <AppButton
            class="min-h-11"
            data-testid="update-known-save"
            :loading="knownClaiming"
            :disabled="!knownCount || (known?.reading ?? false)"
            @click="saveKnown"
          >
            {{ $t('skills.bootstrap.claim', { count: knownCount }, knownCount) }}
          </AppButton>
        </div>
      </template>
    </AppModal>
  </div>
</template>

<style scoped>
/* Small buttons keep their look; the tappable area reaches 44px. */
.touch-hit { position: relative; }
.touch-hit::after { content: ''; position: absolute; inset-inline: 0; top: 50%; height: 2.75rem; transform: translateY(-50%); }
</style>

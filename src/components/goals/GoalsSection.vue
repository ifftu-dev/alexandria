<script setup lang="ts">
// "Your goals": search the catalogue, add or remove goals, map a job
// description, and pick each goal's badge. Goals are saved the moment they
// are added or removed (the `learner.targets` setting), so the section has no
// save step. Onboarding, the Goals page and Home's add-goal entry all use it.
// Young learners see school work, exams and topics; job roles and job
// descriptions are left out.
import { computed, onBeforeUnmount, onMounted, ref, useId } from 'vue'
import { useI18n } from 'vue-i18n'
import { useGoals } from '@/composables/useGoals'
import { useLocalApi } from '@/composables/useLocalApi'
import { onProfileLocked } from '@/composables/useProfiles'
import { useSettings } from '@/composables/useSettings'
import { AppButton } from '@/components/ui'
import GoalBadge from './GoalBadge.vue'
import GoalBadgePicker from './GoalBadgePicker.vue'
import GoalPicker from './GoalPicker.vue'
import { resolveGoalBadge } from '@/utils/goalBadge'
import { errorMessage } from '@/utils/errorMessage'
import type { Goal, GoalTemplate, SkillInfo, SubjectInfo } from '@/types'
import {
  filtersFor, goalOptions, matchOptions, optionForGoal, suggestedOptions, topicSourceKey,
  type GoalFilter, type GoalOption,
} from './goalOptions'
import { GOAL_ICONS } from './goalIcons'

const props = withDefaults(defineProps<{
  young: boolean
  age: number | null
  /** Step number beside the heading; none outside onboarding. */
  number?: number
  /** No card frame (inside a dialog). */
  plain?: boolean
}>(), { number: undefined, plain: false })

const { t } = useI18n()
const { invoke } = useLocalApi()
const { goals, addGoal, removeGoal, resolveGoal, listGoalTemplates } = useGoals()
const headingId = `goals-section-${useId()}`

const catalogue = ref<GoalOption[]>([])
const catalogueState = ref<'loading' | 'ready' | 'failed'>('loading')
const filter = ref<GoalFilter>('all')
const query = ref('')
const busyGoal = ref<string | null>(null)
const goalError = ref('')
const jdOpen = ref(false)
let catalogueRequest = 0

async function loadCatalogue() {
  const request = ++catalogueRequest
  catalogueState.value = 'loading'
  try {
    const [templates, subjects] = await Promise.all([
      listGoalTemplates(),
      invoke<SubjectInfo[]>('list_subjects', { subjectFieldId: null }).catch(() => [] as SubjectInfo[]),
    ])
    if (request !== catalogueRequest) return
    catalogue.value = goalOptions(templates as GoalTemplate[], subjects)
    catalogueState.value = 'ready'
  } catch {
    if (request === catalogueRequest) catalogueState.value = 'failed'
  }
}

const filters = computed(() => filtersFor(props.young).map((id) => ({
  id,
  label: t({
    all: 'onboarding.goals.filterAll',
    exam: 'onboarding.goals.filterExam',
    job_role: 'onboarding.goals.filterJob',
    curriculum: 'onboarding.goals.filterSchool',
    topic: 'onboarding.goals.filterTopic',
  }[id]),
})))

const matches = computed(() => matchOptions(catalogue.value, filter.value, query.value, props.young))
const suggestions = computed(() =>
  suggestedOptions(catalogue.value, filter.value, props.young, props.age)
    .filter((option) => !goals.value.some((goal) => optionForGoal(goal, [option]))))

interface GoalRow { id: string; title: string; meta: string; icon: string; goal?: Goal; option?: GoalOption }

function kindLabel(kind: GoalOption['kind'] | Goal['kind']): string {
  switch (kind) {
    case 'exam': return t('goals.picker.exam')
    case 'job_role': return t('goals.picker.jobRole')
    case 'curriculum': return t('goals.picker.curriculum')
    case 'topic': return t('onboarding.goals.kindTopic')
    case 'jd': return t('goals.picker.jobDescription')
    default: return t('goals.picker.learningGoal')
  }
}

function rowFor(option: GoalOption): GoalRow {
  const goal = goals.value.find((saved) => optionForGoal(saved, [option]))
  return {
    id: option.id,
    title: option.label,
    meta: t('onboarding.goals.rowMeta', { kind: kindLabel(option.kind), skills: t('onboarding.goals.skillCount', { count: option.skillCount }, option.skillCount) }),
    icon: GOAL_ICONS[option.kind],
    goal,
    option,
  }
}

function rowForGoal(goal: Goal): GoalRow {
  const option = optionForGoal(goal, catalogue.value)
  if (option) return rowFor(option)
  const count = goal.goal_skill_ids.length
  return {
    id: `goal:${goal.id}`,
    title: goal.label,
    meta: t('onboarding.goals.rowMeta', { kind: kindLabel(goal.kind), skills: t('onboarding.goals.skillCount', { count }, count) }),
    icon: GOAL_ICONS.other,
    goal,
  }
}

/** Searching lists matches; otherwise the saved goals, then two more ideas. */
const rows = computed<GoalRow[]>(() => query.value.trim()
  ? matches.value.map(rowFor)
  : [...goals.value.map(rowForGoal), ...suggestions.value.slice(0, 2).map(rowFor)])

async function addOption(option: GoalOption) {
  if (busyGoal.value) return
  busyGoal.value = option.id
  goalError.value = ''
  try {
    if (option.subject) {
      const skills = await invoke<SkillInfo[]>('list_skills', { subjectId: option.subject.id, search: null, bloomLevel: null })
      if (!skills.length) throw new Error(t('onboarding.goals.topicEmpty'))
      await addGoal({
        label: option.label,
        goalSkillIds: skills.map((skill) => skill.id),
        kind: 'learning_goal',
        sourceKey: topicSourceKey(option.subject.id),
      })
    } else if (option.template) {
      const tpl = option.template
      const resolved = await resolveGoal(tpl.kind === 'curriculum'
        ? { kind: 'curriculum', board: tpl.board ?? '', grade: tpl.grade ?? '' }
        : { kind: tpl.kind, key: tpl.key })
      await addGoal({
        label: resolved.label,
        goalSkillIds: resolved.goal_skill_ids,
        kind: tpl.kind,
        sourceKey: tpl.key,
        resolutionProvenance: resolved.resolution_provenance,
        taxonomyVersion: resolved.taxonomy_version,
      })
    }
  } catch (cause) {
    goalError.value = errorMessage(cause)
  } finally {
    busyGoal.value = null
  }
}

async function toggleRow(row: GoalRow) {
  if (row.goal) {
    goalError.value = ''
    try { await removeGoal(row.goal.id) } catch (cause) { goalError.value = errorMessage(cause) }
  } else if (row.option) {
    await addOption(row.option)
  }
}

const removeLockListener = onProfileLocked(() => {
  catalogueRequest++
  catalogue.value = []
  catalogueState.value = 'loading'
  query.value = ''
  goalError.value = ''
  jdOpen.value = false
})
onMounted(() => {
  // Goals live in a setting; make sure the cache is up before the first add.
  void useSettings().initialize().catch(() => {})
  void loadCatalogue()
})
onBeforeUnmount(() => { catalogueRequest++; removeLockListener() })
</script>

<template>
  <section class="ogs-sec" :class="{ 'ogs-sec--plain': plain }" :aria-labelledby="headingId" data-goals-section>
    <header class="ogs-head">
      <span v-if="number" class="ogs-num" aria-hidden="true">{{ number }}</span>
      <h2 :id="headingId">{{ young ? $t('onboarding.goals.goalsTitleYoung') : $t('onboarding.goals.goalsTitle') }}</h2>
      <span v-if="goals.length" class="ogs-count">{{ $t('onboarding.goals.chosen', { count: goals.length }) }}</span>
    </header>

    <label class="ogs-search field-shell">
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path stroke-linecap="round" d="m21 21-4.35-4.35M17 10.5a6.5 6.5 0 11-13 0 6.5 6.5 0 0113 0z" /></svg>
      <input class="field-bare"
        v-model="query"
        type="search"
        :aria-label="young ? $t('onboarding.goals.searchYoung') : $t('onboarding.goals.search')"
        :placeholder="young ? $t('onboarding.goals.searchYoung') : $t('onboarding.goals.search')"
      >
    </label>
    <div class="ogs-chips ogs-filters" role="group" :aria-label="$t('onboarding.goals.filterLabel')">
      <button
        v-for="option in filters"
        :key="option.id"
        type="button"
        class="ogs-chip pressable"
        :class="{ 'ogs-chip--on': filter === option.id }"
        :aria-pressed="filter === option.id"
        @click="filter = option.id"
      >
        {{ option.label }}
      </button>
    </div>

    <p v-if="catalogueState === 'loading'" role="status" class="ogs-hint">{{ $t('common.actions.loading') }}</p>
    <div v-else-if="catalogueState === 'failed'" class="ogs-inline">
      <p role="alert" class="ogs-hint ogs-hint--error">{{ $t('onboarding.goals.loadFailed') }}</p>
      <AppButton size="sm" variant="outline" @click="loadCatalogue">{{ $t('common.actions.retry') }}</AppButton>
    </div>
    <template v-else-if="!query.trim() && !goals.length">
      <p class="ogs-label">{{ $t('onboarding.goals.suggested') }}</p>
      <div class="ogs-chips">
        <button
          v-for="option in suggestions"
          :key="option.id"
          type="button"
          class="ogs-chip ogs-chip--add pressable"
          :disabled="busyGoal !== null"
          :aria-busy="busyGoal === option.id || undefined"
          @click="addOption(option)"
        >
          <span aria-hidden="true">+</span> {{ option.label }}
        </button>
      </div>
    </template>
    <template v-else>
      <p v-if="query.trim() && !rows.length" role="status" class="ogs-hint">{{ $t('onboarding.goals.noMatches', { query: query.trim() }) }}</p>
      <ul class="ogs-list">
        <li v-for="row in rows" :key="row.id" class="ogs-row" :class="{ 'ogs-row--on': row.goal }">
          <GoalBadgePicker v-if="row.goal" :goal-id="row.goal.id">
            <template #trigger="{ open }">
              <button
                type="button"
                class="ogs-ic ogs-ic--badge pressable"
                :aria-label="$t('goals.badge.chooseFor', { name: row.title })"
                @click="open"
              >
                <GoalBadge :badge="resolveGoalBadge(row.goal.id, row.goal.badge)" />
              </button>
            </template>
          </GoalBadgePicker>
          <span v-else class="ogs-ic"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" :d="row.icon" /></svg></span>
          <span class="ogs-row__body">
            <span class="ogs-row__title">{{ row.title }}</span>
            <span class="ogs-row__meta">{{ row.meta }}</span>
          </span>
          <button
            v-if="row.goal"
            type="button"
            class="ogs-added pressable"
            :aria-label="$t('onboarding.goals.removeGoal', { name: row.title })"
            @click="toggleRow(row)"
          >
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="m5 12 5 5L20 6" /></svg>
            {{ $t('onboarding.goals.added') }}
          </button>
          <AppButton
            v-else
            size="sm"
            variant="outline"
            :loading="busyGoal === row.id"
            :disabled="busyGoal !== null && busyGoal !== row.id"
            :aria-label="$t('onboarding.goals.addGoal', { name: row.title })"
            @click="toggleRow(row)"
          >
            {{ $t('onboarding.goals.add') }}
          </AppButton>
        </li>
      </ul>
    </template>
    <p v-if="goalError" role="alert" class="ogs-hint ogs-hint--error">{{ goalError }}</p>

    <template v-if="!young">
      <button type="button" class="ogs-link" :aria-expanded="jdOpen" @click="jdOpen = !jdOpen">
        {{ jdOpen ? $t('onboarding.goals.jdHide') : $t('onboarding.goals.jdLink') }}
      </button>
      <GoalPicker v-if="jdOpen" :only="['jd']" class="ogs-jd" @added="jdOpen = false" />
    </template>
  </section>
</template>

<style scoped src="./goalSetup.css"></style>

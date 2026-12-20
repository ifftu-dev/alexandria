<script setup lang="ts">
// Onboarding's one step for "where are you headed" and "what do you already
// know". Goals are saved the moment they are added (the `learner.targets`
// setting). Known skills are claimed on Continue: those read from a document
// carry its provenance, those picked by hand are self-declared. Under-13s get
// the young variant: school subjects instead of job roles, skills as chips to
// tap, a report card instead of a resume.
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useGoals } from '@/composables/useGoals'
import { useLocalApi } from '@/composables/useLocalApi'
import { onProfileLocked } from '@/composables/useProfiles'
import { useReviewedSkills } from '@/composables/useReviewedSkills'
import { useSettings } from '@/composables/useSettings'
import { useSkillBootstrap } from '@/composables/useSkillBootstrap'
import { AppButton } from '@/components/ui'
import GoalPicker from '@/components/goals/GoalPicker.vue'
import { detectDocumentType, type DocumentType } from '@/utils/documentType'
import { errorMessage } from '@/utils/errorMessage'
import type { Goal, GoalTemplate, SkillInfo, SkillSuggestion, SubjectInfo } from '@/types'
import {
  filtersFor, goalOptions, matchOptions, optionForGoal, suggestedOptions, topicSourceKey,
  type GoalFilter, type GoalOption,
} from './goalOptions'

const props = defineProps<{ young: boolean; age: number | null }>()
const emit = defineEmits<{ done: [] }>()

const { t } = useI18n()
const { invoke } = useLocalApi()
const { goals, addGoal, removeGoal, resolveGoal, listGoalTemplates } = useGoals()
const { pickFile, readFile, extract, confirm } = useSkillBootstrap()

const ICONS: Record<GoalOption['kind'] | 'other', string> = {
  exam: 'M9 12h6m-6 4h6m2 5H7a2 2 0 01-2-2V5a2 2 0 012-2h5.586a1 1 0 01.707.293l5.414 5.414a1 1 0 01.293.707V19a2 2 0 01-2 2z',
  job_role: 'M20.25 14.15v4.25c0 1.094-.787 2.036-1.872 2.18-2.087.277-4.216.42-6.378.42s-4.291-.143-6.378-.42c-1.085-.144-1.872-1.086-1.872-2.18v-4.25m16.5 0a2.18 2.18 0 00.75-1.661V8.706c0-1.081-.768-2.015-1.837-2.175a48.114 48.114 0 00-3.413-.387m4.5 8.006c-.194.165-.42.295-.673.38A23.978 23.978 0 0112 15.75c-2.648 0-5.195-.429-7.577-1.22a2.016 2.016 0 01-.673-.38m0 0A2.18 2.18 0 013 12.489V8.706c0-1.081.768-2.015 1.837-2.175a48.111 48.111 0 013.413-.387m7.5 0V5.25A2.25 2.25 0 0013.5 3h-3a2.25 2.25 0 00-2.25 2.25v.894m7.5 0a48.667 48.667 0 00-7.5 0',
  curriculum: 'M12 6.253v13m0-13C10.832 5.477 9.246 5 7.5 5S4.168 5.477 3 6.253v13C4.168 18.477 5.754 18 7.5 18s3.332.477 4.5 1.253m0-13C13.168 5.477 14.754 5 16.5 5c1.747 0 3.332.477 4.5 1.253v13C19.832 18.477 18.247 18 16.5 18c-1.746 0-3.332.477-4.5 1.253',
  topic: 'M9.813 15.904L9 18.75l-.813-2.846a4.5 4.5 0 00-3.09-3.09L2.25 12l2.846-.813a4.5 4.5 0 003.09-3.09L9 5.25l.813 2.846a4.5 4.5 0 003.09 3.09L15.75 12l-2.846.813a4.5 4.5 0 00-3.09 3.09z',
  other: 'M3 3v1.5M3 21v-6m0 0 2.77-.693a9 9 0 0 1 6.208.682l.108.054a9 9 0 0 0 6.086.71l3.114-.732a48.524 48.524 0 0 1-.005-10.499l-3.11.732a9 9 0 0 1-6.085-.711l-.108-.054a9 9 0 0 0-6.208-.682L3 4.5M3 15V4.5',
}

// ── Goals ────────────────────────────────────────────────────────
const catalogue = ref<GoalOption[]>([])
const catalogueState = ref<'loading' | 'ready' | 'failed'>('loading')
const filter = ref<GoalFilter>('all')
const query = ref('')
const busyGoal = ref<string | null>(null)
const goalError = ref('')
const jdOpen = ref(false)

async function loadCatalogue() {
  catalogueState.value = 'loading'
  try {
    const [templates, subjects] = await Promise.all([
      listGoalTemplates(),
      invoke<SubjectInfo[]>('list_subjects', { subjectFieldId: null }).catch(() => [] as SubjectInfo[]),
    ])
    catalogue.value = goalOptions(templates as GoalTemplate[], subjects)
    catalogueState.value = 'ready'
  } catch {
    catalogueState.value = 'failed'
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
    icon: ICONS[option.kind],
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
    icon: ICONS.other,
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

// ── What you already know ────────────────────────────────────────
type KnownMode = 'start' | 'file' | 'pick'
const knownMode = ref<KnownMode>(props.young ? 'pick' : 'start')
const knownError = ref('')

// From a document
const fileName = ref('')
const contentHash = ref<string | undefined>(undefined)
const docText = ref('')
const docType = ref<DocumentType>('resume')
const reading = ref(false)
const noTextFromFile = ref(false)
const docSuggestions = ref<SkillSuggestion[]>([])
const reviewSource = ref('')
const reviewed = useReviewedSkills(reviewSource, () => 'document_claim', docSuggestions)
const docChosen = ref<Set<string>>(new Set())
let docRequest = 0

const strongMatches = computed(() => reviewed.value.filter((skill) => skill.score >= 0.6 || docChosen.value.has(skill.skill_id)))
const possibleMatches = computed(() => reviewed.value.filter((skill) => skill.score < 0.6 && !docChosen.value.has(skill.skill_id)))
const docTypes = computed<{ id: DocumentType; label: string }[]>(() => [
  { id: 'resume', label: t('onboarding.goals.readAsResume') },
  { id: 'transcript', label: t(props.young ? 'onboarding.goals.readAsReportCard' : 'onboarding.goals.readAsTranscript') },
  { id: 'accredited_credential', label: t('onboarding.goals.readAsCertificate') },
])

function resetDocument() {
  docRequest++
  fileName.value = ''
  contentHash.value = undefined
  docText.value = ''
  noTextFromFile.value = false
  docSuggestions.value = []
  reviewSource.value = ''
  docChosen.value = new Set()
}

async function chooseFile() {
  knownError.value = ''
  const request = ++docRequest
  const path = await pickFile().catch((cause: unknown) => { knownError.value = errorMessage(cause); return null })
  if (!path || request !== docRequest) return
  resetDocument()
  const current = docRequest
  knownMode.value = 'file'
  reading.value = true
  try {
    const picked = await readFile(path)
    if (current !== docRequest) return
    fileName.value = path.split(/[\\/]/).pop() ?? path
    contentHash.value = picked.hash
    if (picked.text.trim()) await findSkills(picked.text, current)
    else noTextFromFile.value = true
  } catch (cause) {
    if (current === docRequest) knownError.value = errorMessage(cause)
  } finally {
    if (current === docRequest) reading.value = false
  }
}

async function findSkills(text: string, request = ++docRequest) {
  reading.value = true
  knownError.value = ''
  try {
    const found = await extract(text)
    if (request !== docRequest) return
    docText.value = text
    docType.value = props.young && detectDocumentType(text) === 'resume' ? 'transcript' : detectDocumentType(text)
    docSuggestions.value = found
    reviewSource.value = text
    docChosen.value = new Set(found.filter((skill) => skill.score >= 0.6).map((skill) => skill.skill_id))
    noTextFromFile.value = false
    if (!found.length) knownError.value = t('skills.bootstrap.noSkillsFound')
  } catch (cause) {
    if (request === docRequest) knownError.value = errorMessage(cause)
  } finally {
    if (request === docRequest) reading.value = false
  }
}

function toggleDoc(id: string) {
  const next = new Set(docChosen.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
  docChosen.value = next
}

function selectAllStrong() {
  docChosen.value = new Set([...docChosen.value, ...strongMatches.value.map((skill) => skill.skill_id)])
}

// Picked by hand
const allSkills = ref<SkillInfo[] | null>(null)
const skillQuery = ref('')
const handChosen = ref<Map<string, string>>(new Map())

async function loadSkills() {
  if (allSkills.value) return
  try {
    allSkills.value = await invoke<SkillInfo[]>('list_skills', { subjectId: null, search: null, bloomLevel: null })
  } catch (cause) {
    knownError.value = errorMessage(cause)
    allSkills.value = []
  }
}

/** Skills from the chosen goals first; with none, the ones most others build on. */
const skillChips = computed(() => {
  const skills = allSkills.value ?? []
  const needle = skillQuery.value.trim().toLocaleLowerCase()
  let list: { id: string; name: string }[]
  if (needle) {
    list = skills.filter((skill) => skill.name.toLocaleLowerCase().includes(needle))
  } else {
    const goalIds = new Set(goals.value.flatMap((goal) => goal.goal_skill_ids))
    list = goalIds.size
      ? skills.filter((skill) => goalIds.has(skill.id))
      : [...skills].filter((skill) => skill.prerequisite_count === 0).sort((a, b) => b.dependent_count - a.dependent_count)
  }
  const shown = list.slice(0, 12).map((skill) => ({ id: skill.id, name: skill.name }))
  const extra = [...handChosen.value].filter(([id]) => !shown.some((skill) => skill.id === id)).map(([id, name]) => ({ id, name }))
  return [...extra, ...shown]
})

function toggleHand(skill: { id: string; name: string }) {
  const next = new Map(handChosen.value)
  if (next.has(skill.id)) next.delete(skill.id)
  else next.set(skill.id, skill.name)
  handChosen.value = next
}

watch(knownMode, (mode) => { if (mode === 'pick') void loadSkills() }, { immediate: true })

// ── Continue ─────────────────────────────────────────────────────
const claiming = ref(false)
const docIds = computed(() => reviewed.value.filter((skill) => docChosen.value.has(skill.skill_id)).map((skill) => skill.skill_id))
const handIds = computed(() => [...handChosen.value.keys()].filter((id) => !docIds.value.includes(id)))
const skillCount = computed(() => docIds.value.length + handIds.value.length)

const continueLabel = computed(() => {
  const goalCount = goals.value.length
  const goalPart = t('onboarding.goals.goalCount', { count: goalCount }, goalCount)
  const skillPart = t('onboarding.goals.skillCount', { count: skillCount.value }, skillCount.value)
  if (goalCount && skillCount.value) return t('onboarding.goals.continueBoth', { goals: goalPart, skills: skillPart })
  if (goalCount) return t('onboarding.goals.continueWith', { what: goalPart })
  if (skillCount.value) return t('onboarding.goals.continueWith', { what: skillPart })
  return t('common.actions.continue')
})

async function finish() {
  if (claiming.value) return
  claiming.value = true
  knownError.value = ''
  try {
    if (docIds.value.length) await confirm(docIds.value, docType.value, contentHash.value)
    if (handIds.value.length) await confirm(handIds.value, 'self_declared')
    emit('done')
  } catch (cause) {
    knownError.value = errorMessage(cause)
  } finally {
    claiming.value = false
  }
}

const removeLockListener = onProfileLocked(() => { resetDocument(); handChosen.value = new Map(); allSkills.value = null })
onMounted(() => {
  // Goals live in a setting; make sure the cache is up before the first add.
  void useSettings().initialize().catch(() => {})
  void loadCatalogue()
})
onBeforeUnmount(() => { docRequest++; removeLockListener() })
</script>

<template>
  <div class="ogs">
    <h1 class="ogs-h">{{ young ? $t('onboarding.goals.headingYoung') : $t('onboarding.goals.heading') }}</h1>
    <p class="ogs-sub">{{ $t('onboarding.goals.subtitle') }}</p>

    <div class="ogs-grid">
      <!-- 1 · Goals -->
      <section class="ogs-sec" aria-labelledby="ogs-goals">
        <header class="ogs-head">
          <span class="ogs-num" aria-hidden="true">1</span>
          <h2 id="ogs-goals">{{ young ? $t('onboarding.goals.goalsTitleYoung') : $t('onboarding.goals.goalsTitle') }}</h2>
          <span v-if="goals.length" class="ogs-count">{{ $t('onboarding.goals.chosen', { count: goals.length }) }}</span>
        </header>

        <label class="ogs-search">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path stroke-linecap="round" d="m21 21-4.35-4.35M17 10.5a6.5 6.5 0 11-13 0 6.5 6.5 0 0113 0z" /></svg>
          <input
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
              <span class="ogs-ic"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" :d="row.icon" /></svg></span>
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

      <!-- 2 · What you already know -->
      <section class="ogs-sec" aria-labelledby="ogs-known">
        <header class="ogs-head">
          <span class="ogs-num" aria-hidden="true">2</span>
          <h2 id="ogs-known">{{ young ? $t('onboarding.goals.knownTitleYoung') : $t('onboarding.goals.knownTitle') }}</h2>
          <span v-if="skillCount" class="ogs-count">{{ $t('onboarding.goals.chosen', { count: skillCount }) }}</span>
        </header>

        <template v-if="knownMode === 'start'">
          <div class="ogs-drop">
            <span class="ogs-drop__ic"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.6" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="M19.5 14.25v-2.625a3.375 3.375 0 00-3.375-3.375h-1.5A1.125 1.125 0 0113.5 7.125v-1.5a3.375 3.375 0 00-3.375-3.375H8.25m6.75 12l-3-3m0 0l-3 3m3-3v6m-1.5-15H5.625c-.621 0-1.125.504-1.125 1.125v17.25c0 .621.504 1.125 1.125 1.125h12.75c.621 0 1.125-.504 1.125-1.125V11.25a9 9 0 00-9-9z" /></svg></span>
            <strong>{{ $t('onboarding.goals.dropTitle') }}</strong>
            <span>{{ $t('onboarding.goals.dropHint') }}</span>
            <AppButton size="sm" variant="outline" @click="chooseFile">{{ $t('skills.bootstrap.chooseFile') }}</AppButton>
          </div>
          <button type="button" class="ogs-link ogs-link--center" @click="knownMode = 'pick'">{{ $t('onboarding.goals.pickInstead') }}</button>
        </template>

        <template v-else-if="knownMode === 'file'">
          <div class="ogs-file">
            <span class="ogs-ic"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" :d="ICONS.exam" /></svg></span>
            <span class="ogs-row__body">
              <span class="ogs-row__title">{{ fileName || $t('skills.bootstrap.filePlaceholder') }}</span>
              <label v-if="docSuggestions.length" class="ogs-row__meta ogs-readas">
                <span>{{ $t('onboarding.goals.readAs') }}</span>
                <select v-model="docType">
                  <option v-for="option in docTypes" :key="option.id" :value="option.id">{{ option.label }}</option>
                </select>
              </label>
              <span v-else class="ogs-row__meta">{{ reading ? $t('onboarding.goals.reading') : $t('onboarding.goals.selfReported') }}</span>
            </span>
            <button type="button" class="ogs-link ogs-link--inline" :disabled="reading" @click="chooseFile">{{ $t('onboarding.goals.changeFile') }}</button>
          </div>

          <template v-if="noTextFromFile">
            <p role="status" class="ogs-note">{{ $t('skills.bootstrap.noTextFromFile') }}</p>
            <textarea v-model="docText" rows="5" class="ogs-text" :aria-label="$t('skills.bootstrap.textPlaceholder')" :placeholder="$t('skills.bootstrap.textPlaceholder')" />
            <AppButton size="sm" variant="outline" :loading="reading" :disabled="!docText.trim()" class="ogs-self-start" @click="findSkills(docText)">
              {{ $t('skills.bootstrap.findSkills') }}
            </AppButton>
          </template>

          <template v-if="strongMatches.length">
            <div class="ogs-subhead">
              <span>{{ $t('onboarding.goals.strongMatches') }}</span>
              <button type="button" class="ogs-link ogs-link--inline" @click="selectAllStrong">{{ $t('onboarding.goals.selectAll') }}</button>
            </div>
            <ul class="ogs-checks">
              <li v-for="skill in strongMatches" :key="skill.skill_id">
                <label>
                  <input type="checkbox" class="ogs-box" :checked="docChosen.has(skill.skill_id)" @change="toggleDoc(skill.skill_id)">
                  <span class="ogs-checks__name">{{ skill.name }}</span>
                  <span class="ogs-checks__quote">“{{ skill.matched }}”</span>
                </label>
              </li>
            </ul>
          </template>
          <template v-if="possibleMatches.length">
            <div class="ogs-subhead"><span>{{ $t('onboarding.goals.possibleMatches', { count: possibleMatches.length }) }}</span></div>
            <div class="ogs-chips">
              <button
                v-for="skill in possibleMatches"
                :key="skill.skill_id"
                type="button"
                class="ogs-chip ogs-chip--add pressable"
                @click="toggleDoc(skill.skill_id)"
              >
                <span aria-hidden="true">+</span> {{ skill.name }}
              </button>
            </div>
          </template>
          <button type="button" class="ogs-link" @click="resetDocument(); knownMode = 'pick'">{{ $t('onboarding.goals.pickInstead') }}</button>
        </template>

        <template v-else>
          <label class="ogs-search">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path stroke-linecap="round" d="m21 21-4.35-4.35M17 10.5a6.5 6.5 0 11-13 0 6.5 6.5 0 0113 0z" /></svg>
            <input
              v-model="skillQuery"
              type="search"
              :aria-label="young ? $t('onboarding.goals.skillSearchYoung') : $t('onboarding.goals.skillSearch')"
              :placeholder="young ? $t('onboarding.goals.skillSearchYoung') : $t('onboarding.goals.skillSearch')"
            >
          </label>
          <p class="ogs-label">
            {{ young ? $t('onboarding.goals.tapYoung') : goals.length ? $t('onboarding.goals.fromGoals') : $t('onboarding.goals.commonStart') }}
          </p>
          <p v-if="allSkills === null" role="status" class="ogs-hint">{{ $t('common.actions.loading') }}</p>
          <p v-else-if="!skillChips.length" role="status" class="ogs-hint">{{ $t('onboarding.goals.noSkills') }}</p>
          <div v-else class="ogs-chips">
            <button
              v-for="skill in skillChips"
              :key="skill.id"
              type="button"
              class="ogs-chip pressable"
              :class="handChosen.has(skill.id) ? 'ogs-chip--on' : 'ogs-chip--add'"
              :aria-pressed="handChosen.has(skill.id)"
              @click="toggleHand(skill)"
            >
              <svg v-if="handChosen.has(skill.id)" class="ogs-chip__tick" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="m5 12 5 5L20 6" /></svg>
              <span v-else aria-hidden="true">+</span>
              {{ skill.name }}
            </button>
          </div>
          <p class="ogs-hint">{{ young ? $t('onboarding.goals.pickHintYoung') : $t('onboarding.goals.pickHint') }}</p>
          <button type="button" class="ogs-link" @click="chooseFile">
            {{ young ? $t('onboarding.goals.fileInsteadYoung') : $t('onboarding.goals.fileInstead') }}
          </button>
        </template>
        <p v-if="knownError" role="alert" class="ogs-hint ogs-hint--error">{{ knownError }}</p>
      </section>
    </div>

    <footer class="ogs-foot">
      <button type="button" class="ogs-skip" :disabled="claiming" @click="emit('done')">{{ $t('onboarding.goals.skip') }}</button>
      <button type="button" class="ogs-cta" :disabled="claiming || reading" :aria-busy="claiming || undefined" @click="finish">{{ continueLabel }}</button>
    </footer>
  </div>
</template>

<style scoped>
.ogs-h {
  margin: 0 0 0.4375rem;
  color: var(--app-foreground);
  font-family: 'Libre Baskerville', 'DM Serif Display', Georgia, serif;
  font-size: 1.375rem;
  font-weight: 400;
  letter-spacing: -0.03em;
  line-height: 1.2;
  text-wrap: balance;
}
.ogs-sub { margin: 0 0 1.25rem; color: var(--app-muted-foreground); font-size: 0.875rem; line-height: 1.5; }
.ogs-grid { display: grid; gap: 1.25rem; }
.ogs-sec { display: flex; flex-direction: column; gap: 0.75rem; min-width: 0; }
.ogs-sec + .ogs-sec { padding-top: 1.25rem; border-top: 1px solid var(--app-border); }
.ogs-head { display: flex; align-items: center; gap: 0.5rem; }
.ogs-head h2 { margin: 0; color: var(--app-foreground); font-size: 0.9375rem; font-weight: 650; }
.ogs-num {
  display: grid;
  flex: none;
  place-items: center;
  width: 1.375rem;
  height: 1.375rem;
  border-radius: 50%;
  background: color-mix(in srgb, var(--app-primary) 16%, transparent);
  color: var(--app-primary-ink);
  font-size: 0.6875rem;
  font-weight: 700;
}
.ogs-count { margin-inline-start: auto; color: var(--app-primary-ink); font-size: 0.75rem; font-weight: 600; }
.ogs-search {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  min-height: 2.75rem;
  padding: 0 0.75rem;
  border: 1px solid var(--app-border);
  border-radius: 0.625rem;
  background: var(--app-background);
  color: var(--app-muted-foreground);
}
.ogs-search:focus-within { outline: 2px solid var(--app-ring); outline-offset: 1px; }
.ogs-search svg { flex: none; width: 1rem; height: 1rem; }
.ogs-search input { flex: 1; min-width: 0; border: 0; background: none; outline: none; box-shadow: none; color: var(--app-foreground); font-size: 1rem; }
.ogs-search input:focus-visible { outline: none; box-shadow: none; }
.ogs-search input::placeholder { color: var(--app-muted-foreground); }
.ogs-chips { display: flex; flex-wrap: wrap; gap: 0.375rem; }
.ogs-chip {
  display: inline-flex;
  align-items: center;
  gap: 0.3rem;
  min-height: 2.25rem;
  padding: 0.25rem 0.75rem;
  border: 1px solid var(--app-border);
  border-radius: 999px;
  background: transparent;
  color: var(--app-muted-foreground);
  font-size: 0.8125rem;
  cursor: pointer;
}
.ogs-chip:disabled { opacity: 0.6; cursor: default; }
.ogs-chip--add { color: var(--app-foreground); }
.ogs-chip--add span { color: var(--app-primary-ink); font-weight: 700; }
.ogs-chip--on {
  border-color: var(--app-primary);
  background: color-mix(in srgb, var(--app-primary) 12%, transparent);
  color: var(--app-primary-ink);
  font-weight: 600;
}
.ogs-chip__tick { width: 0.75rem; height: 0.75rem; }
/* The type filters stay on one line; they scroll sideways on the narrowest phones. */
.ogs-filters { flex-wrap: nowrap; gap: 0.3rem; overflow-x: auto; scrollbar-width: none; }
.ogs-filters .ogs-chip { flex: none; min-height: 2.25rem; padding-inline: 0.625rem; font-size: 0.75rem; }
.ogs-label { margin: 0.25rem 0 -0.25rem; color: var(--app-muted-foreground); font-size: 0.75rem; font-weight: 600; }
.ogs-hint { margin: 0; color: var(--app-muted-foreground); font-size: 0.75rem; }
.ogs-hint--error { color: var(--app-error); }
.ogs-inline { display: flex; flex-wrap: wrap; align-items: center; gap: 0.75rem; }
.ogs-list { display: flex; flex-direction: column; gap: 0.5rem; margin: 0; padding: 0; list-style: none; }
.ogs-row, .ogs-file {
  display: flex;
  align-items: center;
  gap: 0.75rem;
  padding: 0.625rem 0.75rem;
  border: 1px solid var(--app-border);
  border-radius: 0.75rem;
  background: var(--app-card);
}
.ogs-row--on {
  border-color: color-mix(in srgb, var(--app-primary) 55%, var(--app-border));
  background: color-mix(in srgb, var(--app-primary) 7%, var(--app-card));
}
.ogs-ic {
  display: grid;
  flex: none;
  place-items: center;
  width: 2.25rem;
  height: 2.25rem;
  border-radius: 0.5625rem;
  background: color-mix(in srgb, var(--app-foreground) 7%, transparent);
  color: var(--app-muted-foreground);
}
.ogs-row--on .ogs-ic { background: var(--app-primary); color: var(--app-primary-foreground); }
.ogs-ic svg { width: 1.125rem; height: 1.125rem; }
.ogs-row__body { display: flex; flex: 1; flex-direction: column; min-width: 0; }
.ogs-row__title {
  display: -webkit-box;
  overflow: hidden;
  padding-bottom: 2px;
  color: var(--app-foreground);
  font-size: 0.875rem;
  font-weight: 600;
  line-height: 1.3;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 2;
}
.ogs-row__meta { color: var(--app-muted-foreground); font-size: 0.75rem; }
.ogs-readas { display: inline-flex; flex-wrap: wrap; align-items: center; gap: 0.25rem; }
.ogs-readas select {
  max-width: 100%;
  padding: 0 0.25rem;
  border: 0;
  border-radius: 0.375rem;
  background: color-mix(in srgb, var(--app-primary) 10%, transparent);
  color: var(--app-primary-ink);
  font-size: 0.75rem;
  font-weight: 600;
}
.ogs-added {
  display: inline-flex;
  flex: none;
  align-items: center;
  gap: 0.25rem;
  min-height: 2.25rem;
  padding: 0 0.5rem;
  border: 0;
  border-radius: 0.5rem;
  background: none;
  color: var(--app-success-text);
  font-size: 0.75rem;
  font-weight: 600;
  cursor: pointer;
}
.ogs-added:hover { background: color-mix(in srgb, var(--app-success) 10%, transparent); }
.ogs-added svg { width: 0.75rem; height: 0.75rem; }
.ogs-link {
  align-self: flex-start;
  min-height: 2.25rem;
  padding: 0.25rem 0;
  border: 0;
  background: none;
  color: var(--app-primary-ink);
  font-size: 0.8125rem;
  font-weight: 500;
  text-align: start;
  cursor: pointer;
}
.ogs-link:disabled { opacity: 0.5; cursor: default; }
.ogs-link--center { align-self: center; }
.ogs-link--inline { flex: none; min-height: 0; padding: 0; }
.ogs-self-start { align-self: flex-start; }
.ogs-jd { padding: 0.875rem; border: 1px solid var(--app-border); border-radius: 0.75rem; }
.ogs-drop {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 0.375rem;
  padding: 1.25rem 1rem;
  border: 1.5px dashed var(--app-border);
  border-radius: 0.875rem;
  color: var(--app-muted-foreground);
  font-size: 0.75rem;
  text-align: center;
}
.ogs-drop strong { color: var(--app-foreground); font-size: 0.875rem; font-weight: 600; }
.ogs-drop__ic {
  display: grid;
  place-items: center;
  width: 2.75rem;
  height: 2.75rem;
  margin-bottom: 0.25rem;
  border-radius: 50%;
  background: color-mix(in srgb, var(--app-primary) 12%, transparent);
  color: var(--app-primary-ink);
}
.ogs-drop__ic svg { width: 1.375rem; height: 1.375rem; }
.ogs-drop :deep(.btn) { margin-top: 0.375rem; }
.ogs-note {
  margin: 0;
  padding: 0.5rem 0.75rem;
  border: 1px solid color-mix(in srgb, var(--app-warning) 25%, transparent);
  border-radius: 0.5rem;
  background: color-mix(in srgb, var(--app-warning) 10%, transparent);
  color: var(--app-foreground);
  font-size: 0.8125rem;
}
.ogs-text {
  width: 100%;
  padding: 0.5rem 0.75rem;
  border: 1px solid var(--app-border);
  border-radius: 0.625rem;
  background: var(--app-background);
  color: var(--app-foreground);
  font-size: 1rem;
}
.ogs-subhead {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: -0.25rem;
  color: var(--app-muted-foreground);
  font-size: 0.75rem;
  font-weight: 600;
}
.ogs-checks { display: flex; flex-direction: column; gap: 0.375rem; margin: 0; padding: 0; list-style: none; }
.ogs-checks label {
  display: flex;
  align-items: center;
  gap: 0.625rem;
  min-height: 2.75rem;
  padding: 0.375rem 0.75rem;
  border: 1px solid color-mix(in srgb, var(--app-primary) 45%, var(--app-border));
  border-radius: 0.625rem;
  background: color-mix(in srgb, var(--app-primary) 6%, transparent);
  cursor: pointer;
}
.ogs-box { flex: none; width: 1.125rem; height: 1.125rem; accent-color: var(--app-primary); }
.ogs-checks__name { flex: 1; min-width: 0; color: var(--app-foreground); font-size: 0.875rem; font-weight: 500; }
.ogs-checks__quote {
  max-width: 45%;
  overflow: hidden;
  color: var(--app-muted-foreground);
  font-size: 0.75rem;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.ogs-foot { display: flex; align-items: center; justify-content: space-between; gap: 0.75rem; margin-top: 1.5rem; }
.ogs-skip {
  flex: none;
  min-height: 2.75rem;
  padding: 0.5rem 0;
  border: 0;
  background: none;
  color: var(--app-muted-foreground);
  font-size: 0.875rem;
  cursor: pointer;
}
.ogs-cta {
  min-height: 2.75rem;
  padding: 0.5rem 1.25rem;
  border: 0;
  border-radius: 0.75rem;
  background: var(--app-primary);
  box-shadow: 0 10px 24px -10px var(--app-primary);
  color: var(--app-primary-foreground);
  font-size: 0.875rem;
  font-weight: 700;
  cursor: pointer;
}
.ogs-cta:hover:not(:disabled) { background: var(--app-primary-hover); }
.ogs-cta:disabled { opacity: 0.6; cursor: default; box-shadow: none; }
@media (min-width: 640px) {
  .ogs-search input, .ogs-text { font-size: 0.875rem; }
}
@media (min-width: 1024px) {
  .ogs-h { font-size: 1.75rem; }
  .ogs-sub { margin-bottom: 1.75rem; font-size: 0.9375rem; }
  .ogs-grid { grid-template-columns: 1fr 1fr; align-items: start; gap: 1.25rem; }
  .ogs-sec {
    padding: 1.125rem;
    border: 1px solid color-mix(in srgb, var(--app-border) 70%, transparent);
    border-radius: 1rem;
    background: color-mix(in srgb, var(--app-foreground) 3%, transparent);
  }
  .ogs-sec + .ogs-sec { padding-top: 1.125rem; border-top: 1px solid color-mix(in srgb, var(--app-border) 70%, transparent); }
  .ogs-foot { margin-top: 1.75rem; }
  .ogs-cta { min-height: 3rem; padding-inline: 2rem; font-size: 0.9375rem; }
}
</style>

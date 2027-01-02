<script setup lang="ts">
// "What you already know": the learner's starting skills. Skills read from a
// document carry its provenance (resume, transcript or certificate, with the
// stored file as evidence); skills picked by hand are self-declared. Nothing
// is claimed until the parent calls `claim()`. Skills the learner already
// holds (earned, verified or claimed before) are shown as held and never
// claimed again. Under-13s tap skills as chips and add a report card instead
// of a resume.
import { computed, onBeforeUnmount, onMounted, ref, useId, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useGoals } from '@/composables/useGoals'
import { useLocalApi } from '@/composables/useLocalApi'
import { onProfileLocked } from '@/composables/useProfiles'
import { useReviewedSkills } from '@/composables/useReviewedSkills'
import { useSkillBootstrap } from '@/composables/useSkillBootstrap'
import { AppButton } from '@/components/ui'
import { detectDocumentType, type DocumentType } from '@/utils/documentType'
import { errorMessage } from '@/utils/errorMessage'
import type { SkillInfo, SkillSuggestion, VerifiableCredential } from '@/types'
import { GOAL_ICONS } from './goalIcons'

const props = withDefaults(defineProps<{
  young: boolean
  /** Step number beside the heading; none outside onboarding. */
  number?: number
  /** No card frame (inside a dialog or page). */
  plain?: boolean
}>(), { number: undefined, plain: false })

const { t } = useI18n()
const { invoke } = useLocalApi()
const { goals } = useGoals()
const { pickFile, readFile, extract, confirm } = useSkillBootstrap()
const headingId = `known-skills-${useId()}`

/** Bumped when the profile locks: late answers for the old profile are dropped. */
let profileGeneration = 0

type KnownMode = 'start' | 'file' | 'pick'
const knownMode = ref<KnownMode>(props.young ? 'pick' : 'start')
const knownError = ref('')

// ── Held already ─────────────────────────────────────────────────
const held = ref<Set<string>>(new Set())

/** Skills the learner's active credentials already cover. */
async function loadHeld() {
  const generation = profileGeneration
  try {
    const did = await invoke<string | null>('get_local_did')
    const credentials = did ? await invoke<VerifiableCredential[]>('list_credentials', { subject: did, activeOnly: true }) : []
    if (generation !== profileGeneration) return
    const ids = new Set<string>()
    for (const credential of credentials ?? []) {
      const subject = credential.credentialSubject
      if (subject?.id === did && typeof subject.skillId === 'string' && subject.skillId) ids.add(subject.skillId)
    }
    held.value = ids
  } catch {
    // Without the list nothing is marked held; the claim still goes ahead.
  }
}

// ── From a document ──────────────────────────────────────────────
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

const fresh = computed(() => reviewed.value.filter((skill) => !held.value.has(skill.skill_id)))
const heldMatches = computed(() => reviewed.value.filter((skill) => held.value.has(skill.skill_id)))
const strongMatches = computed(() => fresh.value.filter((skill) => skill.score >= 0.6 || docChosen.value.has(skill.skill_id)))
const possibleMatches = computed(() => fresh.value.filter((skill) => skill.score < 0.6 && !docChosen.value.has(skill.skill_id)))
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
  reading.value = false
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
    docChosen.value = new Set(found.filter((skill) => skill.score >= 0.6 && !held.value.has(skill.skill_id)).map((skill) => skill.skill_id))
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

// ── Picked by hand ───────────────────────────────────────────────
const allSkills = ref<SkillInfo[] | null>(null)
const skillQuery = ref('')
const handChosen = ref<Map<string, string>>(new Map())

async function loadSkills() {
  if (allSkills.value) return
  const generation = profileGeneration
  try {
    const skills = await invoke<SkillInfo[]>('list_skills', { subjectId: null, search: null, bloomLevel: null })
    if (generation === profileGeneration) allSkills.value = skills
  } catch (cause) {
    if (generation !== profileGeneration) return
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
  if (held.value.has(skill.id)) return
  const next = new Map(handChosen.value)
  if (next.has(skill.id)) next.delete(skill.id)
  else next.set(skill.id, skill.name)
  handChosen.value = next
}

watch(knownMode, (mode) => { if (mode === 'pick') void loadSkills() }, { immediate: true })

// ── Claim ────────────────────────────────────────────────────────
const claiming = ref(false)
const docIds = computed(() => fresh.value.filter((skill) => docChosen.value.has(skill.skill_id)).map((skill) => skill.skill_id))
const handIds = computed(() => [...handChosen.value.keys()].filter((id) => !held.value.has(id) && !docIds.value.includes(id)))
const skillCount = computed(() => docIds.value.length + handIds.value.length)

/**
 * Claims the chosen skills: document ones with its type and evidence, hand
 * picked ones as self-declared. Returns how many were claimed, or null when a
 * claim failed (the error shows in the section). What did go through is
 * marked held, so trying again never claims a skill twice.
 */
async function claim(): Promise<number | null> {
  if (claiming.value) return null
  const generation = profileGeneration
  claiming.value = true
  knownError.value = ''
  let claimed = 0
  try {
    const docs = docIds.value
    const hand = handIds.value
    if (docs.length) {
      claimed += await confirm(docs, docType.value, contentHash.value)
      if (generation !== profileGeneration) return null
      await loadHeld()
    }
    if (hand.length) {
      claimed += await confirm(hand, 'self_declared')
      if (generation !== profileGeneration) return null
      await loadHeld()
    }
    if (generation !== profileGeneration) return null
    if (docs.length) resetDocument()
    handChosen.value = new Map()
    if (knownMode.value === 'file') knownMode.value = props.young ? 'pick' : 'start'
    return claimed
  } catch (cause) {
    if (generation === profileGeneration) {
      knownError.value = errorMessage(cause)
      await loadHeld()
    }
    return null
  } finally {
    if (generation === profileGeneration) claiming.value = false
  }
}

defineExpose({ skillCount, reading, claiming, claim })

const removeLockListener = onProfileLocked(() => {
  profileGeneration++
  resetDocument()
  handChosen.value = new Map()
  allSkills.value = null
  held.value = new Set()
  claiming.value = false
  knownError.value = ''
})
onMounted(() => { void loadHeld() })
onBeforeUnmount(() => { docRequest++; profileGeneration++; removeLockListener() })
</script>

<template>
  <section class="ogs-sec" :class="{ 'ogs-sec--plain': plain }" :aria-labelledby="headingId" data-known-skills-section>
    <header class="ogs-head">
      <span v-if="number" class="ogs-num" aria-hidden="true">{{ number }}</span>
      <h2 :id="headingId">{{ young ? $t('onboarding.goals.knownTitleYoung') : $t('onboarding.goals.knownTitle') }}</h2>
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
        <span class="ogs-ic"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" :d="GOAL_ICONS.exam" /></svg></span>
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
      <template v-if="heldMatches.length">
        <div class="ogs-subhead"><span>{{ $t('onboarding.goals.alreadyHeld', { count: heldMatches.length }) }}</span></div>
        <div class="ogs-chips" data-held-matches>
          <span v-for="skill in heldMatches" :key="skill.skill_id" class="ogs-chip ogs-chip--held">
            <svg class="ogs-chip__tick" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="m5 12 5 5L20 6" /></svg>
            {{ skill.name }}
          </span>
        </div>
      </template>
      <button type="button" class="ogs-link" @click="resetDocument(); knownMode = 'pick'">{{ $t('onboarding.goals.pickInstead') }}</button>
    </template>

    <template v-else>
      <label class="ogs-search field-shell">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path stroke-linecap="round" d="m21 21-4.35-4.35M17 10.5a6.5 6.5 0 11-13 0 6.5 6.5 0 0113 0z" /></svg>
        <input class="field-bare"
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
        <template v-for="skill in skillChips" :key="skill.id">
          <button
            v-if="held.has(skill.id)"
            type="button"
            class="ogs-chip ogs-chip--held"
            disabled
            :aria-label="$t('onboarding.goals.heldSkill', { name: skill.name })"
          >
            <svg class="ogs-chip__tick" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" aria-hidden="true"><path stroke-linecap="round" stroke-linejoin="round" d="m5 12 5 5L20 6" /></svg>
            {{ skill.name }}
          </button>
          <button
            v-else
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
        </template>
      </div>
      <p class="ogs-hint">{{ young ? $t('onboarding.goals.pickHintYoung') : $t('onboarding.goals.pickHint') }}</p>
      <button type="button" class="ogs-link" @click="chooseFile">
        {{ young ? $t('onboarding.goals.fileInsteadYoung') : $t('onboarding.goals.fileInstead') }}
      </button>
    </template>
    <p v-if="knownError" role="alert" class="ogs-hint ogs-hint--error">{{ knownError }}</p>
  </section>
</template>

<style scoped src="./goalSetup.css"></style>

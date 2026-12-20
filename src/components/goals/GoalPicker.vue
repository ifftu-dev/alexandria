<script setup lang="ts">
// Set a learning goal. Exam / curriculum / job-role pick from offline
// templates that resolve directly to target skills; a job
// description (link or pasted text) is parsed on-device into skill
// *suggestions* the learner confirms before they become a goal.
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { onProfileLocked } from '@/composables/useProfiles'
import { useGoals } from '@/composables/useGoals'
import { useReviewedSkills } from '@/composables/useReviewedSkills'
import { AppButton, AppInput, AppBadge } from '@/components/ui'
import type { Goal, GoalTemplate, SkillSuggestion } from '@/types'

type Tab = 'exam' | 'curriculum' | 'job_role' | 'jd' | 'learning_goal'
/** `only` limits the picker to these ways of setting a goal; one hides the tab row. */
const props = defineProps<{ only?: Tab[] }>()
const emit = defineEmits<{ added: [goal: Goal] }>()

const { t } = useI18n()
const { listGoalTemplates, resolveGoal, addGoal } = useGoals()

const tabs = computed<{ id: Tab; label: string }[]>(() => [
  { id: 'job_role' as const, label: t('goals.picker.jobRole') },
  { id: 'exam' as const, label: t('goals.picker.exam') },
  { id: 'curriculum' as const, label: t('goals.picker.curriculum') },
  { id: 'learning_goal' as const, label: t('goals.picker.learningGoal') },
  { id: 'jd' as const, label: t('goals.picker.jobDescription') },
].filter((entry) => !props.only || props.only.includes(entry.id)))
const tab = ref<Tab>(props.only?.[0] ?? 'job_role')

const templates = ref<GoalTemplate[]>([])
const selectedKey = ref('')
const busy = ref(false)
const error = ref('')
const templatesLoading = ref(true)
const templatesError = ref('')
let templateGeneration = 0

// JD path
const jdMode = ref<'link' | 'paste'>('paste')
const jdText = ref('')
const reviewSource = ref('')
const jdUrl = ref('')
const suggestions = ref<SkillSuggestion[]>([])
const visibleSuggestions = useReviewedSkills(reviewSource, () => tab.value === 'learning_goal' ? 'learning_goal' : 'job_description', suggestions)
const chosen = ref<Set<string>>(new Set())
const jdLabel = ref('')

let generation = 0
function clearSuggestions() {
  reviewSource.value = ''
  generation++
  suggestions.value = []; chosen.value = new Set(); jdLabel.value = ''; error.value = ''; busy.value = false
}
watch([jdText, jdUrl, jdMode, tab], clearSuggestions, { flush: 'sync' })
const removeProfileListener = onProfileLocked(() => { clearSuggestions(); templateGeneration++; templates.value = []; selectedKey.value = ''; templatesLoading.value = false; templatesError.value = ''; jdText.value = ''; jdUrl.value = '' })
onBeforeUnmount(() => { generation++; templateGeneration++; removeProfileListener() })

async function loadTemplates() {
  const requestGeneration = ++templateGeneration
  const kind = tab.value
  templates.value = []
  selectedKey.value = ''
  templatesError.value = ''
  templatesLoading.value = false
  if (kind === 'jd' || kind === 'learning_goal') return
  templatesLoading.value = true
  try {
    const loaded = await listGoalTemplates(kind)
    if (requestGeneration === templateGeneration) templates.value = loaded
  } catch (e) {
    if (requestGeneration === templateGeneration) templatesError.value = String(e)
  } finally {
    if (requestGeneration === templateGeneration) templatesLoading.value = false
  }
}
onMounted(loadTemplates)
watch(tab, () => {
  error.value = ''
  suggestions.value = []
  void loadTemplates()
})

// Curriculum templates carry board+grade; group is nicer but a flat select
// keyed by `key` is enough for the genesis set.
async function addTemplateGoal() {
  const tpl = templates.value.find((t) => t.key === selectedKey.value)
  if (!tpl) return
  busy.value = true
  error.value = ''
  try {
    const res = await resolveGoal(
      tab.value === 'curriculum'
        ? { kind: 'curriculum', board: tpl.board ?? '', grade: tpl.grade ?? '' }
        : { kind: tab.value as 'exam' | 'job_role', key: tpl.key },
    )
    const goal = await addGoal({
      label: res.label,
      goalSkillIds: res.goal_skill_ids,
      kind: tab.value as Exclude<Tab, 'jd' | 'learning_goal'>,
      sourceKey: tpl.key,
      resolutionProvenance: res.resolution_provenance,
      taxonomyVersion: res.taxonomy_version,
    })
    emit('added', goal)
  } catch (e) {
    error.value = String(e)
  } finally {
    busy.value = false
  }
}

async function parseJd() {
  reviewSource.value = ''
  const requestGeneration = ++generation
  busy.value = true
  error.value = ''
  suggestions.value = []
  try {
    const res = await resolveGoal(
      tab.value === 'learning_goal'
        ? { kind: 'learning_goal', text: jdText.value }
        : jdMode.value === 'link'
        ? { kind: 'jd_link', url: jdUrl.value.trim() }
        : { kind: 'jd_text', text: jdText.value },
    )
    if (requestGeneration !== generation) return
    suggestions.value = res.suggestions
    reviewSource.value = tab.value === 'learning_goal' || jdMode.value === 'paste' ? jdText.value : ''
    jdLabel.value = res.label
    // Pre-check strong matches (score >= 0.6).
    chosen.value = new Set(res.suggestions.filter((s) => s.score >= 0.6).map((s) => s.skill_id))
    if (!res.suggestions.length) error.value = t('goals.picker.noMatchingSkills')
  } catch (e) {
    if (requestGeneration === generation) error.value = String(e)
  } finally {
    if (requestGeneration === generation) busy.value = false
  }
}

function toggle(id: string) {
  const next = new Set(chosen.value)
  if (next.has(id)) next.delete(id)
  else next.add(id)
  chosen.value = next
}

async function addJdGoal() {
  const ids = visibleSuggestions.value.filter((s) => chosen.value.has(s.skill_id)).map((s) => s.skill_id)
  if (!ids.length) return
  busy.value = true
  try {
    const goal = await addGoal({
      label: jdLabel.value || jdText.value.trim().slice(0, 160),
      goalSkillIds: ids,
      kind: tab.value === 'learning_goal' ? 'learning_goal' : 'jd',
      sourceUrl: tab.value === 'jd' && jdMode.value === 'link' ? jdUrl.value.trim() : undefined,
      resolutionProvenance: tab.value === 'learning_goal' ? 'goal_parsed' : 'jd_parsed',
    })
    suggestions.value = []
    jdText.value = ''
    jdUrl.value = ''
    emit('added', goal)
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div class="space-y-5">
    <div v-if="tabs.length > 1" class="flex flex-wrap gap-2">
      <button
        v-for="t in tabs"
        :key="t.id"
        class="pressable min-h-11 rounded-full border px-3 py-1.5 text-sm"
        :aria-pressed="tab === t.id"
        :disabled="busy"
        :class="tab === t.id
          ? 'border-primary bg-primary/10 text-primary-text'
          : 'border-border text-muted-foreground hover:border-primary/40'"
        @click="tab = t.id"
      >
        {{ t.label }}
      </button>
    </div>

    <!-- Curated template picker -->
    <div v-if="tab !== 'jd' && tab !== 'learning_goal'" class="space-y-3">
      <p v-if="templatesLoading" role="status" class="text-sm text-muted-foreground">{{ $t('common.actions.loading') }}</p>
      <div v-else-if="templatesError" class="space-y-2">
        <p role="alert" class="text-sm text-error">{{ templatesError }}</p>
        <AppButton variant="outline" @click="loadTemplates">{{ $t('common.actions.retry') }}</AppButton>
      </div>
      <p v-else-if="!templates.length" role="status" class="text-sm text-muted-foreground">{{ $t('goals.picker.noTemplates') }}</p>
      <select
        v-else
        v-model="selectedKey"
        :disabled="busy"
        :aria-label="$t('goals.picker.selectPrompt', { type: tabs.find(t => t.id === tab)?.label })"
        class="min-h-11 w-full rounded-lg border border-border bg-background px-3 py-2 text-base sm:text-sm text-foreground"
      >
        <option value="" disabled hidden>{{ $t('goals.picker.selectPrompt', { type: tabs.find(t => t.id === tab)?.label }) }}</option>
        <option v-for="tpl in templates" :key="tpl.key" :value="tpl.key">{{ tpl.label }}</option>
      </select>
      <AppButton :disabled="!selectedKey || templatesLoading || !!templatesError" :loading="busy" @click="addTemplateGoal">
        {{ $t('goals.picker.setAsGoal') }}
      </AppButton>
    </div>

    <!-- Job-description parser -->
    <div v-else class="space-y-3">
      <div v-if="tab === 'jd'" class="flex gap-2 text-sm">
        <button
          class="rounded px-2 py-1"
          :class="jdMode === 'paste' ? 'text-primary' : 'text-muted-foreground'"
          @click="jdMode = 'paste'"
        >{{ $t('goals.picker.pasteText') }}</button>
        <button
          class="rounded px-2 py-1"
          :class="jdMode === 'link' ? 'text-primary' : 'text-muted-foreground'"
          @click="jdMode = 'link'"
        >{{ $t('goals.picker.fromLink') }}</button>
      </div>
      <AppInput
        v-if="tab === 'jd' && jdMode === 'link'"
        v-model="jdUrl"
        :label="$t('goals.picker.jobPostingUrl')"
        placeholder="https://…"
      />
      <textarea
        v-else
        v-model="jdText"
        rows="6"
        class="w-full rounded-lg border border-border bg-background px-3 py-2 text-base sm:text-sm text-foreground"
        :placeholder="$t(tab === 'learning_goal' ? 'goals.picker.goalPlaceholder' : 'goals.picker.jdPlaceholder')"
      />
      <AppButton
        variant="outline"
        :loading="busy"
        :disabled="tab === 'jd' && jdMode === 'link' ? !jdUrl.trim() : !jdText.trim()"
        @click="parseJd"
      >
        {{ $t('goals.picker.findSkills') }}
      </AppButton>

      <div v-if="visibleSuggestions.length" class="space-y-2">
        <p class="text-sm text-muted-foreground">
          {{ $t('goals.picker.foundSkills') }}
        </p>
        <label
          v-for="s in visibleSuggestions"
          :key="s.skill_id"
          class="flex items-start gap-3 rounded-lg border border-border p-2.5 text-sm"
        >
          <input type="checkbox" class="mt-0.5 flex-none" :checked="chosen.has(s.skill_id)" @change="toggle(s.skill_id)" />
          <span class="min-w-0 flex-1">
            <span class="block break-words text-foreground">{{ s.name }}</span>
            <span class="block break-words text-xs text-muted-foreground">{{ $t('goals.picker.matched', { term: s.matched }) }}</span>
          </span>
          <AppBadge v-if="s.score >= 0.6" variant="success" class="flex-none">{{ $t('goals.picker.strongMatch') }}</AppBadge>
        </label>
        <AppButton :loading="busy" :disabled="!chosen.size" @click="addJdGoal">
          {{ $t('goals.picker.addAsGoal', { count: chosen.size }, chosen.size) }}
        </AppButton>
      </div>
    </div>

    <p v-if="error && !(visibleSuggestions.length && error === t('goals.picker.noMatchingSkills'))" class="text-sm text-error">{{ error }}</p>
  </div>
</template>

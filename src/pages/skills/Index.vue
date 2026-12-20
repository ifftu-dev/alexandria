<script setup lang="ts">
import { ref, computed, nextTick, onBeforeUnmount, onMounted, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { getProfileSessionToken } from '@/composables/profileSession'
import { useSettings } from '@/composables/useSettings'
import { useGoals } from '@/composables/useGoals'
import { useLocalApi } from '@/composables/useLocalApi'
import { useProfiles } from '@/composables/useProfiles'
import { isAtlasTab, useSkillAtlas, type AtlasTab } from '@/composables/useSkillAtlas'
import { useSkillAtlasActions } from '@/composables/useSkillAtlasActions'
import { useSkillAssessment } from '@/composables/useSkillAssessment'
import { useSkillGraphView } from '@/composables/useSkillGraphView'
import { useSkillPortfolio } from '@/composables/useSkillPortfolio'
import { AppButton, AppTabs, EmptyState } from '@/components/ui'
import SkillAtlasExplorer from '@/components/skills/SkillAtlasExplorer.vue'
import { createAtlasPresenter } from '@/components/skills/atlasPresentation'
import BloomSteps from '@/components/skills/BloomSteps.vue'
import MySkillsPanel from '@/components/skills/MySkillsPanel.vue'
import CredentialsList from '@/components/credential/CredentialsList.vue'
import ShareCredentialModal from '@/components/credential/ShareCredentialModal.vue'
import SelectiveShareModal from '@/components/credential/SelectiveShareModal.vue'
import type { SubjectInfo, SkillInfo } from '@/types'
import { BLOOM_ORDER, bloomRank } from '@/utils/bloom'
import type { AtlasField } from '@/utils/skillAtlas'
import { errorMessage } from '@/utils/errorMessage'

const { invoke } = useLocalApi()
const { t } = useI18n()
const router = useRouter()
const route = useRoute()
const { learnSkill, openSkill, actionError } = useSkillAtlasActions('page')
const atlas = useSkillAtlas()
const portfolio = useSkillPortfolio()
const graphView = useSkillGraphView('page')
const { addGoal } = useGoals()
const pendingGoal = ref<string | null>(null)
const goalError = ref<string | null>(null)
const { model, pageView, error } = atlas
const profiles = useProfiles()
const loading = computed(() => atlas.isLoading.value)
const subjects = ref<SubjectInfo[]>([])
const skills = computed(() => model.value?.nodes.map(node => node.skill) ?? [])
const present = createAtlasPresenter(t)
const fields = computed(() => model.value?.fields.filter((field): field is AtlasField & { id: string } => field.id !== null).map(field => ({
  id: field.id, name: present.fieldName(field), icon_emoji: null, skill_count: field.total,
})) ?? [])
const earnedRanks = computed(() => new Map(model.value?.nodes.flatMap(node => (node.earnedBloom ? [[node.skill.id, node.earnedBloom.rank] as const] : [])) ?? []))
const search = ref('')
const selectedField = ref<string | null>(null)
const selectedSubject = ref<string | null>(null)
const activeTab = computed({ get: () => atlas.skillsTab.value, set: (tab: string) => { if (isAtlasTab(tab)) atlas.setSkillsTab(tab) } })

// `?tab=` (from an old /credentials link) opens that tab, then leaves the address.
watch(() => route.query.tab, (tab) => {
  if (!isAtlasTab(tab)) return
  atlas.setSkillsTab(tab)
  const query = { ...route.query }
  delete query.tab
  void router.replace({ query })
}, { immediate: true })

// Summary --------------------------------------------------------------------
const readyNext = computed(() => model.value?.nodes.filter(node => node.readyNext) ?? [])
const portfolioReady = computed(() => portfolio.phase.value === 'ready')
const tabs = computed(() => [
  { key: 'skills', label: t('skills.tabs.mySkills'), count: portfolioReady.value ? portfolio.derived.value.length : undefined },
  { key: 'credentials', label: t('skills.tabs.credentials'), count: portfolioReady.value ? portfolio.held.value.length : undefined },
  { key: 'graph', label: t('skills.tabs.graph') },
  { key: 'browse', label: t('skills.tabs.browse'), count: model.value ? totalSkills.value : undefined },
])
const tiles = computed<{ key: string; tab: AtlasTab; label: string; count: number; sub: string }[]>(() => [
  { key: 'skills', tab: 'skills', label: t('skills.summary.skills'), count: portfolio.derived.value.length,
    sub: portfolio.derived.value.length ? t('skills.summary.selfReported', { count: portfolio.selfReported.value.length }) : t('skills.summary.noneYet') },
  { key: 'verified', tab: 'skills', label: t('skills.summary.verified'), count: portfolio.verified.value.length, sub: t('skills.summary.verifiedSub') },
  { key: 'ready', tab: 'graph', label: t('skills.summary.readyNext'), count: readyNext.value.length, sub: t('skills.summary.readyNextSub') },
  { key: 'credentials', tab: 'credentials', label: t('skills.summary.credentials'), count: portfolio.held.value.length, sub: t('skills.summary.credentialsSub') },
])

// Do this next: verify a self-reported skill, else add a first skill, else learn one that is ready.
const verifyTarget = computed(() => portfolio.selfReported.value[0]?.skill_id ?? null)
const { canAssess } = useSkillAssessment(() => verifyTarget.value)
const nextStep = computed(() => {
  if (!portfolioReady.value) return null
  const verify = verifyTarget.value
  if (verify) {
    const name = portfolio.skillName(verify)
    return canAssess.value
      ? { title: t('skills.next.verifyTitle', { name }), body: t('skills.next.verifyBody'), action: t('skills.next.takeAssessment'), run: () => router.push(`/assessment/${verify}`) }
      : { title: t('skills.next.verifyTitle', { name }), body: t('skills.next.verifyCourseBody'), action: t('skills.next.findCourse'), run: () => learnSkill(verify) }
  }
  if (!portfolio.derived.value.length) {
    return { title: t('skills.next.firstTitle'), body: t('skills.next.firstBody'), action: t('skills.next.firstAction'), run: () => router.push('/skills/import') }
  }
  const learn = readyNext.value[0]
  if (learn) return { title: t('skills.next.learnTitle', { name: learn.skill.name }), body: t('skills.next.learnBody'), action: t('skills.next.findCourse'), run: () => learnSkill(learn.skill.id) }
  return null
})

// Share ------------------------------------------------------------------------
const shareOpen = ref(false)
const selectiveOpen = ref(false)
const selectiveCredentialId = ref<string | null>(null)
function openAdvanced(credentialId: string | null) {
  shareOpen.value = false
  selectiveCredentialId.value = credentialId
  selectiveOpen.value = true
}

watch([profiles.activeProfileId, profiles.isLockBlocked], async ([profile, blocked], _old, onCleanup) => {
  let stale = false
  onCleanup(() => { stale = true })
  pendingGoal.value = null
  goalError.value = null
  subjects.value = []
  search.value = ''
  selectedField.value = selectedSubject.value = null
  if (!profile || blocked) return
  void portfolio.refresh()
  try {
    const result = await invoke<SubjectInfo[]>('list_subjects')
    if (!stale) subjects.value = result
  } catch { /* The shared snapshot exposes load failures and retry. */ }
}, { immediate: true })
onMounted(() => { void atlas.ensureLoaded() })
watch(() => activeTab.value === 'graph' && model.value !== null, (visible, _old, onCleanup) => {
  if (visible) onCleanup(atlas.activateSurface('page'))
}, { immediate: true })

// Graph: one screen. The pane takes the height left in the shell's scroll area,
// so the page never scrolls and the graph and its list each scroll on their own.
const graphPane = ref<HTMLElement | null>(null)
const graphHeight = ref<number | null>(null)
/** How far the pane reaches into the page's bottom padding, kept off the scroll height. */
const graphBleed = ref(0)
/** Space kept clear below the graph (and the phone's raised Ask button). */
const GRAPH_GAP = 24
function fitGraph() {
  const pane = graphPane.value
  const main = pane?.closest('main')
  if (!pane || !main) { graphHeight.value = null; graphBleed.value = 0; return }
  const padding = (element: Element | null) => (element ? Number.parseFloat(getComputedStyle(element).paddingBottom) || 0 : 0)
  const below = padding(main) + padding(main.firstElementChild)
  const top = pane.getBoundingClientRect().top - main.getBoundingClientRect().top + main.scrollTop
  const bleed = Math.max(0, below - GRAPH_GAP)
  const height = Math.floor(main.clientHeight - top - below + bleed)
  // Too short a window to hold the graph: leave the page to scroll as usual.
  if (height < 320) { graphHeight.value = null; graphBleed.value = 0; return }
  graphBleed.value = bleed
  graphHeight.value = height
}
let shellObserver: ResizeObserver | undefined
watch([graphPane, model], () => {
  shellObserver?.disconnect()
  const main = graphPane.value?.closest('main')
  if (!main) return
  if (typeof ResizeObserver !== 'undefined') {
    shellObserver = new ResizeObserver(() => fitGraph())
    shellObserver.observe(main)
  }
  void nextTick(fitGraph)
}, { flush: 'post' })
onBeforeUnmount(() => shellObserver?.disconnect())

// Filter subjects when a field is selected
const filteredSubjects = computed(() => {
  if (!selectedField.value) return subjects.value
  return subjects.value.filter(s => s.subject_field_id === selectedField.value)
})

// Filter skills based on selections and search
const filteredSkills = computed(() => {
  let result = skills.value

  if (selectedSubject.value) {
    result = result.filter(sk => sk.subject_id === selectedSubject.value)
  } else if (selectedField.value) {
    result = result.filter(sk => sk.subject_field_id === selectedField.value)
  }

  if (search.value.trim()) {
    const q = search.value.toLowerCase()
    result = result.filter(
      sk =>
        sk.name.toLowerCase().includes(q) ||
        (sk.description && sk.description.toLowerCase().includes(q)) ||
        sk.bloom_level.toLowerCase().includes(q) ||
        t(`common.bloom.${BLOOM_ORDER[bloomRank(sk.bloom_level)]}`).toLowerCase().includes(q)
    )
  }

  return result
})

// Stats
const totalSkills = computed(() => skills.value.length)

function selectField(id: string | null) {
  selectedField.value = selectedField.value === id ? null : id
  selectedSubject.value = null
}

function selectSubject(id: string | null) {
  selectedSubject.value = selectedSubject.value === id ? null : id
}

function goToSkill(id: string) {
  router.push(`/skills/${id}`)
}

async function goalSkill(skill: SkillInfo) {
  const session = getProfileSessionToken()
  if (!session || pendingGoal.value) return
  pendingGoal.value = skill.id
  goalError.value = null
  try {
    await useSettings().initialize()
    if (session !== getProfileSessionToken()) return
    await addGoal({ label: skill.name, goalSkillIds: [skill.id] })
    if (session === getProfileSessionToken()) await router.push('/goals')
  } catch (cause) {
    if (session === getProfileSessionToken()) goalError.value = errorMessage(cause)
  } finally { if (session === getProfileSessionToken()) pendingGoal.value = null }
}
</script>

<template>
  <div>
    <!-- Header -->
    <div class="mb-4 flex flex-wrap items-center justify-between gap-3" :class="{ 'max-sm:mb-0': activeTab === 'graph' }">
      <h1 class="text-foreground [font-family:Georgia,serif] max-sm:sr-only sm:text-3xl">{{ $t('nav.primary.skillsAndCredentials') }}</h1>
      <div class="flex gap-2 max-sm:w-full" :class="{ 'max-sm:hidden': activeTab === 'graph' }">
        <AppButton
          variant="outline"
          size="sm"
          class="max-sm:flex-1"
          :disabled="!portfolio.held.value.length"
          :title="portfolio.held.value.length ? undefined : $t('skills.page.shareNothing')"
          @click="shareOpen = true"
        >
          {{ $t('credentials.page.share') }}
        </AppButton>
        <AppButton size="sm" class="max-sm:flex-1" @click="router.push('/skills/import')">
          <span aria-hidden="true">+</span> {{ $t('skills.page.addEvidence') }}
        </AppButton>
      </div>
    </div>

    <!-- Summary and the one next step; the Graph tab gives the graph the screen instead. -->
    <template v-if="activeTab !== 'graph' && portfolioReady">
      <div class="skills-summary">
        <button v-for="tile in tiles" :key="tile.key" type="button" class="skills-tile pressable" @click="atlas.setSkillsTab(tile.tab)">
          <b>{{ tile.count }}</b>
          <span class="skills-tile__label">{{ tile.label }}</span>
          <span class="skills-tile__sub">{{ tile.sub }}</span>
        </button>
      </div>
      <div v-if="nextStep" class="skills-next" data-testid="skills-next-step">
        <span class="skills-next__icon" aria-hidden="true">
          <svg class="rtl:-scale-x-100" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M5 12h14M13 6l6 6-6 6" /></svg>
        </span>
        <div class="min-w-0 flex-1">
          <p class="text-[11px] font-semibold uppercase tracking-wider text-primary">{{ $t('skills.next.eyebrow') }}</p>
          <p class="text-sm font-semibold text-foreground">{{ nextStep.title }}</p>
          <p class="text-xs text-muted-foreground">{{ nextStep.body }}</p>
        </div>
        <AppButton size="sm" class="max-sm:w-full" @click="nextStep.run()">{{ nextStep.action }}</AppButton>
      </div>
    </template>

    <!-- Skeleton -->
    <div v-if="loading" class="space-y-6">
      <div class="grid grid-cols-2 sm:grid-cols-4 gap-4">
        <div v-for="i in 4" :key="i" class="animate-pulse rounded-xl bg-card shadow-sm p-5 text-center">
          <div class="h-7 w-10 mx-auto rounded bg-muted-foreground/20 mb-2" />
          <div class="h-3 w-16 mx-auto rounded bg-muted-foreground/10" />
        </div>
      </div>
      <div class="h-10 w-full animate-pulse rounded-lg bg-muted-foreground/8" />
      <div class="flex gap-4">
        <div class="w-64 space-y-3">
          <div v-for="i in 2" :key="i" class="animate-pulse rounded-xl bg-card shadow-sm p-4">
            <div class="h-3 w-20 rounded bg-muted-foreground/15 mb-3" />
            <div v-for="j in 4" :key="j" class="h-7 w-full rounded bg-muted-foreground/8 mb-1.5" />
          </div>
        </div>
        <div class="flex-1 space-y-2">
          <div v-for="i in 5" :key="i" class="animate-pulse rounded-xl bg-card shadow-sm p-4">
            <div class="flex items-start justify-between">
              <div class="space-y-2 flex-1">
                <div class="h-4 w-48 rounded bg-muted-foreground/15" />
                <div class="h-3 w-full rounded bg-muted-foreground/8" />
              </div>
            </div>
          </div>
        </div>
      </div>
    </div>

    <template v-else>
      <p v-if="actionError" role="alert">{{ actionError }}</p>
      <p v-if="goalError" role="alert" class="mb-4">{{ goalError }}</p>
      <div v-if="error" role="alert" class="mb-4"><p>{{ error }}</p><button type="button" @click="atlas.refresh('retry')">{{ $t('common.actions.retry') }}</button></div>

      <!-- Tabs -->
      <AppTabs v-model="activeTab" :tabs="tabs" variant="underline" class="mb-4" :aria-label="$t('nav.primary.skillsAndCredentials')" />

      <!-- ============ BROWSE TAB ============ -->
      <div v-if="activeTab === 'browse'" class="space-y-4">
        <!-- Search -->
        <input
          v-model="search"
          class="w-full rounded-lg border border-border bg-background px-4 py-2.5 text-sm text-foreground placeholder-muted-foreground/50 transition-colors focus:border-primary focus:outline-none focus:ring-1 focus:ring-primary"
          :placeholder="$t('skills.browse.searchPlaceholder')"
        >

        <EmptyState
          v-if="totalSkills === 0"
          illustration="network"
          :title="$t('skills.atlas.empty')"
        >
          <template #action>
            <AppButton @click="atlas.refresh('retry')">{{ $t('credentials.page.refresh') }}</AppButton>
          </template>
        </EmptyState>

        <div v-else class="flex flex-col md:flex-row gap-4">
          <!-- Left: Hierarchy panel — collapsible on mobile -->
          <div class="w-full md:w-64 md:flex-shrink-0 space-y-3">
            <!-- Subject Fields -->
            <div class="rounded-xl bg-card shadow-sm p-4">
              <p class="text-[10px] font-semibold text-muted-foreground mb-3 tracking-wider uppercase">{{ $t('skills.browse.areas') }}</p>
              <button
                v-if="selectedField"
                class="w-full text-start text-xs px-2 py-1 mb-1 rounded-lg text-primary hover:bg-primary/10"
                @click="selectField(null)"
              >
                {{ $t('skills.browse.showAll') }}
              </button>
              <div
                v-for="field in fields"
                :key="field.id"
                class="rounded-lg px-2.5 py-2 text-sm cursor-pointer transition-colors"
                :class="selectedField === field.id
                  ? 'bg-primary/10 text-primary-text font-medium'
                  : 'text-foreground hover:bg-muted/50'"
                @click="selectField(field.id)"
              >
                <div class="flex items-center justify-between">
                  <span class="truncate">
                    <span v-if="field.icon_emoji" class="me-1.5">{{ field.icon_emoji }}</span>{{ field.name }}
                  </span>
                  <span class="text-xs text-muted-foreground tabular-nums">{{ field.skill_count }}</span>
                </div>
              </div>
              <p v-if="fields.length === 0" class="text-xs text-muted-foreground italic px-2">
                {{ $t('skills.browse.noAreas') }}
              </p>
            </div>

            <!-- Subjects -->
            <div class="rounded-xl bg-card shadow-sm p-4">
              <p class="text-[10px] font-semibold text-muted-foreground mb-3 tracking-wider uppercase">{{ $t('skills.browse.topics') }}</p>
              <button
                v-if="selectedSubject"
                class="w-full text-start text-xs px-2 py-1 mb-1 rounded-lg text-primary hover:bg-primary/10"
                @click="selectSubject(null)"
              >
                {{ $t('skills.browse.showAll') }}
              </button>
              <div
                v-for="subj in filteredSubjects"
                :key="subj.id"
                class="rounded-lg px-2.5 py-2 text-sm cursor-pointer transition-colors"
                :class="selectedSubject === subj.id
                  ? 'bg-primary/10 text-primary-text font-medium'
                  : 'text-foreground hover:bg-muted/50'"
                @click="selectSubject(subj.id)"
              >
                <div class="flex items-center justify-between">
                  <span class="truncate">{{ subj.name }}</span>
                  <span class="text-xs text-muted-foreground tabular-nums">{{ subj.skill_count }}</span>
                </div>
              </div>
              <p v-if="filteredSubjects.length === 0" class="text-xs text-muted-foreground italic px-2">
                {{ selectedField ? $t('skills.browse.noTopicsInArea') : $t('skills.browse.noTopics') }}
              </p>
            </div>

            <!-- Bloom level legend -->
            <div class="rounded-xl bg-card shadow-sm p-4">
              <p class="text-[10px] font-semibold text-muted-foreground mb-3 tracking-wider uppercase">{{ $t('skills.browse.levels') }}</p>
              <div class="space-y-1.5">
                <div v-for="(level, rank) in BLOOM_ORDER" :key="level" class="flex items-center gap-2 text-xs">
                  <BloomSteps size="sm" :earned="rank" />
                </div>
              </div>
            </div>
          </div>

          <!-- Right: Skill list -->
          <div class="flex-1 min-w-0">
            <div v-if="filteredSkills.length === 0" class="rounded-xl bg-card shadow-sm p-8 text-center">
              <p class="text-sm text-muted-foreground">
                {{ $t('skills.browse.noMatches') }}
              </p>
            </div>

            <div v-else class="space-y-2">
              <p class="text-xs text-muted-foreground mb-3">
                {{ $t('skills.browse.skillCount', { count: filteredSkills.length }, filteredSkills.length) }}
              </p>

              <div
                v-for="skill in filteredSkills"
                :key="skill.id"
                class="rounded-xl bg-card shadow-sm p-4 cursor-pointer transition-shadow hover:shadow-md"
                @click="goToSkill(skill.id)"
              >
                <div class="flex items-start justify-between gap-3">
                  <div class="min-w-0 flex-1">
                    <div class="flex items-center gap-2 mb-1">
                      <h3 class="text-sm font-medium text-foreground truncate">
                        {{ skill.name }}
                      </h3>
                    </div>
                    <BloomSteps class="mb-1" size="sm" :earned="earnedRanks.get(skill.id) ?? null" :aim="bloomRank(skill.bloom_level)" />
                    <p v-if="skill.description" class="text-xs text-muted-foreground line-clamp-2">
                      {{ skill.description }}
                    </p>
                    <div class="flex items-center gap-3 mt-2 text-xs text-muted-foreground">
                      <span v-if="skill.subject_name">{{ skill.subject_field_name }} / {{ skill.subject_name }}</span>
                      <span v-if="skill.prerequisite_count > 0">{{ $t('skills.browse.prerequisitesCount', { count: skill.prerequisite_count }, skill.prerequisite_count) }}</span>
                      <span v-if="skill.dependent_count > 0">{{ $t('skills.browse.unlocksCount', { count: skill.dependent_count }, skill.dependent_count) }}</span>
                    </div>
                  </div>

                  <button
                    class="goal-btn shrink-0"
                    :disabled="pendingGoal !== null"
                    :aria-busy="pendingGoal === skill.id || undefined"
                    :title="$t('skills.browse.goalTitle', { name: skill.name })"
                    @click.stop="goalSkill(skill)"
                  >
                    {{ $t('skills.browse.goal') }}
                  </button>
                </div>
              </div>
            </div>
          </div>
        </div>
      </div>

      <!-- ============ GRAPH TAB ============ -->
      <div v-if="activeTab === 'graph'" ref="graphPane" class="min-h-0" :style="graphHeight ? { height: `${graphHeight}px`, marginBottom: `-${graphBleed}px` } : undefined">
        <SkillAtlasExplorer v-if="model" v-model:view-mode="graphView" :fill="graphHeight !== null" :model="model" :view="pageView" :feedback="atlas.feedbackFor('page')"
          :web-positions="graphView === 'simple' ? atlas.webPositions.value : null" @web-drag="atlas.setWebPositions" @web-reset="atlas.resetWebPositions"
          @update:view="atlas.updateView('page', $event)" @open-skill="openSkill" @learn-skill="learnSkill"
          @feedback-consumed="atlas.acknowledgeFeedback" />
      </div>

      <!-- ============ MY SKILLS / CREDENTIALS TABS ============ -->
      <MySkillsPanel v-if="activeTab === 'skills'" />
      <CredentialsList v-if="activeTab === 'credentials'" />
    </template>

    <ShareCredentialModal
      :open="shareOpen"
      :credentials="portfolio.held.value"
      :skill-name="portfolio.skillName"
      :anchors="portfolio.anchors.value"
      @close="shareOpen = false"
      @advanced="openAdvanced"
    />
    <SelectiveShareModal :open="selectiveOpen" :credential-id="selectiveCredentialId" @close="selectiveOpen = false" />
  </div>
</template>

<style scoped>
.skills-summary { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: 10px; margin-bottom: 10px; }
.skills-tile { display: grid; grid-template-columns: auto minmax(0, 1fr); grid-template-rows: auto auto; column-gap: 12px; align-items: center; padding: 10px 14px; border: 1px solid var(--app-border); border-radius: 12px; background: var(--app-card); text-align: start; transition: border-color var(--duration-fast); }
.skills-tile:hover { border-color: color-mix(in srgb, var(--app-primary) 50%, var(--app-border)); }
.skills-tile b { grid-column: 1; grid-row: 1 / 3; font-size: 28px; line-height: 1; font-weight: 650; color: var(--app-foreground); font-variant-numeric: tabular-nums; }
.skills-tile__label { grid-column: 2; grid-row: 1; font-size: 13px; font-weight: 600; color: var(--app-foreground); }
.skills-tile__sub { grid-column: 2; grid-row: 2; overflow: hidden; font-size: 11px; color: var(--app-muted-foreground); text-overflow: ellipsis; white-space: nowrap; }
.skills-next { display: flex; align-items: center; gap: 12px; padding: 12px 14px; margin-bottom: 14px; border: 1px solid color-mix(in srgb, var(--app-primary) 35%, var(--app-border)); border-radius: 12px; background: color-mix(in srgb, var(--app-primary) 7%, var(--app-card)); }
.skills-next__icon { display: grid; place-items: center; width: 34px; height: 34px; flex-shrink: 0; border-radius: 50%; background: var(--app-primary); color: var(--app-primary-foreground); }
.skills-next__icon svg { width: 18px; height: 18px; }
@media (max-width: 639px) {
  .skills-summary { gap: 6px; }
  .skills-tile { display: flex; flex-direction: column; align-items: flex-start; gap: 2px; min-width: 0; padding: 8px; border-radius: 10px; }
  .skills-tile b { order: -1; font-size: 20px; }
  .skills-tile__label { max-width: 100%; overflow: hidden; font-size: 10.5px; font-weight: 500; color: var(--app-muted-foreground); text-overflow: ellipsis; white-space: nowrap; }
  .skills-tile__sub { display: none; }
  .skills-next { flex-wrap: wrap; gap: 10px; padding: 10px 12px; }
  .skills-next__icon { display: none; }
}
.goal-btn {
  font-size: 0.7rem;
  font-weight: 500;
  padding: 0.25rem 0.6rem;
  border-radius: 999px;
  background: color-mix(in srgb, var(--app-primary) 12%, transparent);
  color: var(--app-primary-ink);
  white-space: nowrap;
  transition: background var(--duration-fast);
}
.goal-btn:hover {
  background: color-mix(in srgb, var(--app-primary) 22%, transparent);
}
</style>

<script setup lang="ts">
// The "My skills" tab: one card per skill the learner holds, each showing the
// Bloom level its evidence reaches and whether anyone but the learner backs it.
import { ref, computed, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { AppButton, AppInput, EmptyState } from '@/components/ui'
import { useSkillPortfolio } from '@/composables/useSkillPortfolio'
import SourceCredentialsModal from '@/components/credential/SourceCredentialsModal.vue'
import ImportCredentialsModal from '@/components/credential/ImportCredentialsModal.vue'
import GraphVisibilityEditor from '@/components/skills/GraphVisibilityEditor.vue'
import BloomSteps from '@/components/skills/BloomSteps.vue'
import type { DerivedSkillState } from '@/types'

const route = useRoute()
const router = useRouter()
const portfolio = useSkillPortfolio()
const { derived, anchors } = portfolio

// Optional skill pre-filter, set via `?skill=` (e.g. the "View credential"
// link from My Learning lands here filtered to a course's skill).
const skillFilter = ref<string | null>(null)
watch(() => route.query.skill, (skill) => { skillFilter.value = typeof skill === 'string' ? skill : null }, { immediate: true })
const search = ref('')
type EvidenceFilter = 'all' | 'verified' | 'self'
const evidenceFilter = ref<EvidenceFilter>('all')
const evidenceFilters: Array<{ key: EvidenceFilter; label: string }> = [
  { key: 'all', label: 'credentials.filter.all' },
  { key: 'verified', label: 'credentials.filter.verified' },
  { key: 'self', label: 'credentials.filter.selfReported' },
]

const sourceOpen = ref(false)
const activeState = ref<DerivedSkillState | null>(null)
const importOpen = ref(false)

// Highest Bloom level first; confidence breaks ties.
const filtered = computed(() => {
  const q = search.value.trim().toLowerCase()
  return derived.value.filter((s) => {
    if (skillFilter.value && s.skill_id !== skillFilter.value) return false
    if (evidenceFilter.value !== 'all' && portfolio.isVerified(s) !== (evidenceFilter.value === 'verified')) return false
    if (!q) return true
    return portfolio.skillName(s.skill_id).toLowerCase().includes(q) || s.skill_id.toLowerCase().includes(q)
  }).sort((a, b) => (portfolio.earnedRank(b) ?? -1) - (portfolio.earnedRank(a) ?? -1) || b.confidence - a.confidence)
})

function clearSkillFilter() {
  skillFilter.value = null
  const query = { ...route.query }
  delete query.skill
  void router.replace({ query })
}

function clearFilters() {
  search.value = ''
  evidenceFilter.value = 'all'
  if (skillFilter.value) clearSkillFilter()
}

function openSources(s: DerivedSkillState) {
  activeState.value = s
  sourceOpen.value = true
}

function openCredential(id: string) {
  sourceOpen.value = false
  router.push({ name: 'credential-detail', params: { id } })
}
</script>

<template>
  <div>
    <!-- Skeleton -->
    <div v-if="portfolio.phase.value === 'loading' || portfolio.phase.value === 'idle'" class="grid gap-4 grid-cols-[repeat(auto-fit,minmax(min(100%,19rem),1fr))]">
      <div v-for="i in 3" :key="i" class="animate-pulse rounded-xl bg-card shadow-sm p-5">
        <div class="h-4 w-32 rounded bg-muted-foreground/15 mb-4" />
        <div class="h-3 w-40 rounded bg-muted-foreground/10" />
      </div>
    </div>

    <div v-else-if="portfolio.phase.value === 'error'" role="alert" class="py-10 text-center">
      <p class="mb-3 text-sm text-muted-foreground">{{ $t('common.pageLoadFailed') }}</p>
      <AppButton variant="outline" @click="portfolio.refresh()">{{ $t('common.actions.retry') }}</AppButton>
    </div>

    <template v-else>
      <!-- Search + evidence filter -->
      <div v-if="derived.length" class="mb-4 flex flex-wrap items-center gap-2">
        <div class="min-w-[14rem] flex-1">
          <AppInput v-model="search" :placeholder="$t('credentials.search.placeholder')" />
        </div>
        <div class="flex gap-1.5" role="group" :aria-label="$t('credentials.filter.label')">
          <button
            v-for="f in evidenceFilters"
            :key="f.key"
            type="button"
            class="evidence-filter pressable"
            :aria-pressed="evidenceFilter === f.key"
            @click="evidenceFilter = f.key"
          >
            {{ $t(f.label) }}
          </button>
        </div>
      </div>

      <!-- Active skill filter chip -->
      <div v-if="skillFilter" class="mb-4 flex items-center gap-2">
        <span class="inline-flex items-center gap-2 rounded-full bg-primary/10 px-3 py-1 text-xs font-medium text-primary-text">
          {{ $t('credentials.filter.skill', { name: portfolio.skillName(skillFilter) }) }}
          <button
            type="button"
            class="text-primary/70 transition-colors hover:text-primary"
            :aria-label="$t('credentials.filter.clear')"
            @click="clearSkillFilter"
          >
            <svg class="h-3 w-3" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2.5">
              <path stroke-linecap="round" stroke-linejoin="round" d="M6 18L18 6M6 6l12 12" />
            </svg>
          </button>
        </span>
      </div>

      <EmptyState
        v-if="derived.length === 0"
        illustration="award"
        :title="$t('credentials.empty.noSkills')"
        :description="$t('credentials.empty.noSkillsBody')"
      >
        <template #action>
          <div class="flex justify-center flex-wrap gap-2">
            <AppButton @click="router.push('/courses')">{{ $t('courses.dashboard.browseCourses') }}</AppButton>
            <AppButton variant="outline" @click="importOpen = true">{{ $t('credentials.page.import') }}</AppButton>
          </div>
        </template>
      </EmptyState>
      <EmptyState v-else-if="filtered.length === 0" :title="$t('credentials.empty.noMatch')">
        <template #action>
          <AppButton variant="outline" @click="clearFilters">{{ $t('credentials.filter.clear') }}</AppButton>
        </template>
      </EmptyState>

      <!-- Skill cards -->
      <div v-else class="grid items-start gap-4 grid-cols-[repeat(auto-fit,minmax(min(100%,19rem),1fr))]">
        <article
          v-for="s in filtered"
          :key="s.skill_id"
          class="card relative p-5 hover:border-primary/50 focus-within:border-primary"
        >
          <div class="flex items-start justify-between gap-3">
            <h2 class="min-w-0 break-words text-base font-semibold text-foreground">{{ portfolio.skillName(s.skill_id) }}</h2>
            <span v-if="portfolio.isVerified(s)" class="evidence-chip evidence-chip--verified">
              <span aria-hidden="true">✓</span> {{ $t('credentials.card.verified') }}
            </span>
            <span v-else class="evidence-chip">{{ $t('credentials.card.selfReported') }}</span>
          </div>
          <BloomSteps class="mt-3" :earned="portfolio.earnedRank(s)" :aim="portfolio.aimRank(s.skill_id)" />
          <div class="mt-3 flex items-center justify-between gap-2 border-t border-border pt-3">
            <span class="min-w-0 text-xs text-muted-foreground">
              {{ $t('credentials.card.evidenceCount', { count: s.active_evidence_count }, s.active_evidence_count) }}
              · {{ $t('credentials.card.confidencePct', { percent: Math.round(s.confidence * 100) }) }}
            </span>
            <button
              v-if="portfolio.isVerified(s)"
              type="button"
              class="shrink-0 text-sm font-medium text-primary hover:underline before:absolute before:inset-0 before:rounded-xl"
              :aria-label="$t('credentials.card.evidenceFor', { name: portfolio.skillName(s.skill_id) })"
              @click="openSources(s)"
            >
              {{ $t('credentials.card.evidenceAction') }} <span aria-hidden="true" class="inline-block rtl:-scale-x-100">→</span>
            </button>
            <button
              v-else
              type="button"
              class="shrink-0 text-sm font-medium text-primary hover:underline before:absolute before:inset-0 before:rounded-xl"
              :aria-label="$t('credentials.card.verifyFor', { name: portfolio.skillName(s.skill_id) })"
              @click="router.push(`/skills/${s.skill_id}`)"
            >
              {{ $t('credentials.card.verifyAction') }} <span aria-hidden="true" class="inline-block rtl:-scale-x-100">→</span>
            </button>
          </div>
        </article>
      </div>

      <details v-if="derived.length" class="card mt-6 p-4">
        <summary class="cursor-pointer text-sm font-medium">{{ $t('skills.visibility.title') }}</summary>
        <GraphVisibilityEditor />
      </details>
    </template>

    <!-- Source / evidence drill-down -->
    <SourceCredentialsModal
      :open="sourceOpen"
      :skill-name="activeState ? portfolio.skillName(activeState.skill_id) : ''"
      :source-count="activeState?.active_evidence_count ?? 0"
      :sources="activeState ? portfolio.sourcesOf(activeState) : []"
      :anchors="anchors"
      @close="sourceOpen = false"
      @open-credential="openCredential"
    />

    <ImportCredentialsModal :open="importOpen" @close="importOpen = false" @imported="portfolio.refresh()" />
  </div>
</template>

<style scoped>
.evidence-filter {
  padding: 0.375rem 0.75rem;
  border: 1px solid var(--app-border);
  border-radius: 999px;
  font-size: 0.75rem;
  font-weight: 500;
  color: var(--app-muted-foreground);
  white-space: nowrap;
}
.evidence-filter[aria-pressed='true'] {
  border-color: var(--app-primary);
  background: color-mix(in srgb, var(--app-primary) 10%, transparent);
  color: var(--app-primary-ink);
}
.evidence-chip {
  flex-shrink: 0;
  padding: 0.125rem 0.5rem;
  border-radius: 999px;
  background: var(--app-muted);
  color: var(--app-muted-foreground);
  font-size: 11px;
  font-weight: 500;
  white-space: nowrap;
}
.evidence-chip--verified {
  background: color-mix(in srgb, var(--app-success) 15%, transparent);
  color: var(--app-success-text);
}
</style>

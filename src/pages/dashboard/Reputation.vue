<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import { useLocalApi } from '@/composables/useLocalApi'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { useWorkspace } from '@/composables/useWorkspace'
import { AppBadge, AppButton, EmptyState } from '@/components/ui'
import type { FullReputationAssertion, ReputationQuery } from '@/types'

const { invoke } = useLocalApi()

const assertions = ref<FullReputationAssertion[]>([])
const loading = ref(true)
const { isInstructor } = useAccountStatus()
const activeTab = ref<'instructor' | 'learner'>(useWorkspace().current.value === 'teach' ? 'instructor' : 'learner')

const loadFailed = ref(false)
onMounted(load)
async function load() {
  loading.value = true
  loadFailed.value = false
  try {
    const query: ReputationQuery = {}
    assertions.value = await invoke<FullReputationAssertion[]>('get_reputation', { query })
  } catch {
    loadFailed.value = true
  } finally {
    loading.value = false
  }
}

const instructorAssertions = computed(() => assertions.value.filter(a => a.role === 'instructor'))
const learnerAssertions = computed(() => assertions.value.filter(a => a.role === 'learner'))

const currentAssertions = computed(() => activeTab.value === 'instructor' ? instructorAssertions.value : learnerAssertions.value)

// Stats
const avgConfidence = computed(() => {
  const list = currentAssertions.value
  if (list.length === 0) return 0
  return list.reduce((sum, a) => sum + a.confidence, 0) / list.length
})

function formatConfidence(n: number): string {
  return `${Math.round(n * 100)}%`
}
</script>

<template>
  <div>
    <!-- Header -->
    <div class="mb-8">
      <h1 class="page-title">{{ $t('dashboard.reputation.title') }}</h1>
      <p class="mt-2 text-muted-foreground">
        {{ $t('dashboard.reputation.subtitle') }}
      </p>
    </div>

    <!-- Skeleton -->
    <div v-if="loading" class="space-y-6">
      <div class="grid gap-4 sm:grid-cols-3">
        <div v-for="i in 3" :key="i" class="animate-pulse rounded-xl bg-card shadow-sm p-6">
          <div class="h-3 w-24 rounded bg-muted-foreground/15 mb-3" />
          <div class="h-8 w-16 rounded bg-muted-foreground/20" />
        </div>
      </div>
      <div class="space-y-3">
        <div v-for="i in 3" :key="i" class="animate-pulse rounded-lg bg-card shadow-sm p-4">
          <div class="flex items-center justify-between mb-3">
            <div class="h-4 w-32 rounded bg-muted-foreground/15" />
            <div class="h-6 w-12 rounded bg-muted-foreground/20" />
          </div>
          <div class="h-1.5 w-full rounded-full bg-muted-foreground/10" />
        </div>
      </div>
    </div>

    <div v-else-if="loadFailed" role="alert" class="py-10 text-center">
      <p class="mb-3 text-sm text-muted-foreground">{{ $t('common.pageLoadFailed') }}</p>
      <AppButton variant="outline" @click="load">{{ $t('common.actions.retry') }}</AppButton>
    </div>
    <template v-else>
      <!-- Tab Navigation -->
      <div class="mb-6 flex gap-1 rounded-lg bg-muted p-1">
        <button
          class="flex-1 rounded-md px-4 py-2 text-sm font-medium transition-colors"
          :class="activeTab === 'instructor'
            ? 'bg-card text-foreground shadow-sm'
            : 'text-muted-foreground hover:text-foreground'"
          @click="activeTab = 'instructor'"
        >
          {{ $t('dashboard.reputation.tabs.instructor') }}
        </button>
        <button
          class="flex-1 rounded-md px-4 py-2 text-sm font-medium transition-colors"
          :class="activeTab === 'learner'
            ? 'bg-card text-foreground shadow-sm'
            : 'text-muted-foreground hover:text-foreground'"
          @click="activeTab = 'learner'"
        >
          {{ $t('dashboard.reputation.tabs.learner') }}
        </button>
      </div>

      <!-- Stats -->
      <div class="mb-8 grid gap-4 sm:grid-cols-2">
        <div class="rounded-xl bg-card shadow-sm p-6">
          <p class="text-sm text-muted-foreground">{{ activeTab === 'instructor' ? $t('dashboard.reputation.stats.skillsTaught') : $t('dashboard.reputation.stats.skillsDemonstrated') }}</p>
          <p class="mt-2 text-3xl font-bold text-foreground">{{ currentAssertions.length }}</p>
        </div>
        <div class="rounded-xl bg-card shadow-sm p-6">
          <p class="text-sm text-muted-foreground">{{ $t('dashboard.reputation.stats.avgConfidence') }}</p>
          <p class="mt-2 text-3xl font-bold text-primary">{{ formatConfidence(avgConfidence) }}</p>
        </div>
      </div>

      <EmptyState
        v-if="currentAssertions.length === 0"
        illustration="award"
        :title="activeTab === 'instructor' ? $t('dashboard.reputation.empty.instructorTitle') : $t('dashboard.reputation.empty.learnerTitle')"
        :description="activeTab === 'instructor' ? $t('dashboard.reputation.empty.instructorBody') : $t('dashboard.reputation.empty.learnerBody')"
      >
        <template #action>
          <AppButton v-if="activeTab === 'instructor' && isInstructor" @click="$router.push('/instructor/courses')">
            {{ $t('nav.primary.myCourses') }}
          </AppButton>
          <AppButton v-else @click="$router.push('/courses')">{{ $t('courses.dashboard.browseCourses') }}</AppButton>
        </template>
      </EmptyState>

      <!-- Assertions -->
      <div v-else class="space-y-3">
        <div
          v-for="assertion in currentAssertions"
          :key="assertion.id"
          class="rounded-lg bg-card shadow-sm p-4 transition-shadow hover:shadow-md"
        >
          <div class="flex items-center justify-between">
            <div>
              <p class="font-medium text-foreground">{{ assertion.skill_id ?? $t('dashboard.reputation.assertion.global') }}</p>
              <div class="mt-1 flex items-center gap-2">
                <AppBadge variant="primary">{{ assertion.role }}</AppBadge>
                <AppBadge v-if="assertion.proficiency_level" variant="secondary">
                  {{ assertion.proficiency_level }}
                </AppBadge>
                <span v-if="assertion.evidence_count" class="text-xs text-muted-foreground">
                  {{ $t('dashboard.reputation.assertion.credentials', { count: assertion.evidence_count }, assertion.evidence_count) }}
                </span>
              </div>
            </div>
            <div class="text-end">
              <p class="text-lg font-bold text-primary">{{ assertion.score.toFixed(3) }}</p>
              <p class="text-xs text-muted-foreground">{{ $t('dashboard.reputation.assertion.confidenceSuffix', { value: formatConfidence(assertion.confidence) }) }}</p>
            </div>
          </div>

          <!-- Confidence bar -->
          <div class="mt-3">
            <div class="flex items-center justify-between text-xs text-muted-foreground">
              <span>{{ $t('dashboard.reputation.assertion.confidence') }}</span>
              <span>{{ formatConfidence(assertion.confidence) }}</span>
            </div>
            <div class="mt-1 h-1.5 overflow-hidden rounded-full bg-muted/30">
              <div
                class="h-full rounded-full bg-accent transition-all"
                :style="{ width: `${Math.round(assertion.confidence * 100)}%` }"
              />
            </div>
          </div>

          <!-- Distribution metrics -->
          <div v-if="assertion.distribution" class="mt-3 grid grid-cols-2 sm:grid-cols-5 gap-3 border-t border-border/50 pt-3">
            <div>
              <p class="text-[10px] uppercase tracking-wider text-muted-foreground">{{ $t('dashboard.reputation.assertion.median') }}</p>
              <p class="text-sm font-medium font-mono text-foreground">{{ assertion.distribution.median_impact.toFixed(3) }}</p>
            </div>
            <div>
              <p class="text-[10px] uppercase tracking-wider text-muted-foreground">{{ $t('dashboard.reputation.assertion.iqr') }}</p>
              <p class="text-sm font-medium font-mono text-foreground">{{ assertion.distribution.impact_p25.toFixed(3) }}–{{ assertion.distribution.impact_p75.toFixed(3) }}</p>
            </div>
            <div>
              <p class="text-[10px] uppercase tracking-wider text-muted-foreground">{{ $t('dashboard.reputation.assertion.learners') }}</p>
              <p class="text-sm font-medium font-mono text-foreground">{{ assertion.distribution.learner_count }}</p>
            </div>
            <div>
              <p class="text-[10px] uppercase tracking-wider text-muted-foreground">{{ $t('dashboard.reputation.assertion.variance') }}</p>
              <p class="text-sm font-medium font-mono text-foreground">{{ assertion.distribution.impact_variance.toFixed(3) }}</p>
            </div>
            <div>
              <p class="text-[10px] uppercase tracking-wider text-muted-foreground">{{ $t('dashboard.reputation.assertion.evidence') }}</p>
              <p class="text-sm font-medium font-mono text-foreground">{{ assertion.evidence_count }}</p>
            </div>
          </div>
        </div>
      </div>
    </template>
  </div>
</template>

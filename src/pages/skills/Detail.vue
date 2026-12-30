<script setup lang="ts">
import { ref, computed, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { useLocalApi } from '@/composables/useLocalApi'
import { usePhoneTopBar } from '@/composables/usePhoneTopBar'
import { useSkillAtlas } from '@/composables/useSkillAtlas'
import { useGoals } from '@/composables/useGoals'
import { AppBadge, AppButton, EmptyState } from '@/components/ui'
import BloomSteps from '@/components/skills/BloomSteps.vue'
import { kindOfType } from '@/components/credential/credentialKind'
import { useSkillAssessment } from '@/composables/useSkillAssessment'
import { useSkillBloom } from '@/composables/useSkillBloom'
import CourseCard from '@/components/course/CourseCard.vue'
import { extractSkillClaim, issuerDid, type SkillDetail, type VerifiableCredential, type Course, type OpinionRow } from '@/types'
import { bloomName, bloomRank } from '@/utils/bloom'

const { invoke } = useLocalApi()
const { t } = useI18n()
const route = useRoute()
const router = useRouter()
const { goals } = useGoals()

// Reactive: this page is reused when the router moves from one skill to
// another (a prerequisite link, a search result), and a value read once at
// setup kept showing the first skill.
const skillId = computed(() => route.params.id as string)

const detail = ref<SkillDetail | null>(null)
const loading = ref(true)
const error = ref<string | null>(null)

// Related content for this skill — courses/tutorials that teach it and
// opinions in its subject field. Ordered by alignment with the user's goals
// first (most impactful to them), then by recency.
const allCourses = ref<Course[]>([])
const allOpinions = ref<OpinionRow[]>([])

// Union of every skill across the user's active goals — used to rank content
// that also advances what they're working toward.
const goalSkillSet = computed(() => new Set(goals.value.flatMap((g) => g.goal_skill_ids)))

function goalOverlap(skillIds: string[] | null | undefined): number {
  if (!skillIds) return 0
  let n = 0
  for (const id of skillIds) if (goalSkillSet.value.has(id)) n++
  return n
}

const relatedCourses = computed<Course[]>(() => {
  const matches = allCourses.value.filter((c) => (c.skill_ids ?? []).includes(skillId.value))
  return [...matches].sort((a, b) => {
    // Most impactful for the user: more overlap with their goals first.
    const g = goalOverlap(b.skill_ids) - goalOverlap(a.skill_ids)
    if (g !== 0) return g
    // Then broader coverage, then most recent.
    const s = (b.skill_ids?.length ?? 0) - (a.skill_ids?.length ?? 0)
    if (s !== 0) return s
    return (b.published_at ?? b.created_at).localeCompare(a.published_at ?? a.created_at)
  })
})

const relatedOpinions = computed<OpinionRow[]>(() => {
  const field = detail.value?.skill.subject_field_id
  if (!field) return []
  return allOpinions.value
    .filter((o) => o.subject_field_id === field && !o.withdrawn)
    .sort((a, b) => b.published_at.localeCompare(a.published_at))
    .slice(0, 6)
})

const hasRelatedContent = computed(
  () => relatedCourses.value.length > 0 || relatedOpinions.value.length > 0,
)

// Credentials the local user holds that target this skill. Read via
// `list_credentials(subject=<localDid>, skill_id=<skillId>)` so only
// the user's own VCs render here.
const myCredentials = ref<VerifiableCredential[]>([])
const localDid = ref<string | null>(null)


const bestCredential = computed<VerifiableCredential | null>(() => {
  let best: VerifiableCredential | null = null
  let bestLevel = -1
  for (const vc of myCredentials.value) {
    const claim = extractSkillClaim(vc.credentialSubject)
    if (!claim) continue
    if (claim.level > bestLevel) {
      bestLevel = claim.level
      best = vc
    }
  }
  return best
})

async function load() {
  const id = skillId.value
  loading.value = true
  error.value = null
  detail.value = null
  try {
    const [d, did, creds, courses, opinions] = await Promise.all([
      invoke<SkillDetail>('get_skill', { skillId: id }),
      invoke<string | null>('get_local_did').catch(() => null),
      invoke<VerifiableCredential[]>('list_credentials', { skillId: id }).catch(() => []),
      invoke<Course[]>('list_courses').catch(() => []),
      invoke<OpinionRow[]>('list_opinions', {
        subjectFieldId: null,
        authorAddress: null,
        includeWithdrawn: false,
        limit: 200,
      }).catch(() => []),
    ])
    detail.value = d
    localDid.value = did
    allCourses.value = courses
    allOpinions.value = opinions
    myCredentials.value = creds.filter((vc) => {
      if (did && vc.credentialSubject.id !== did) return false
      const claim = extractSkillClaim(vc.credentialSubject)
      return claim !== null && claim.skillId === id
    })
  } catch (e: unknown) {
    error.value = typeof e === 'string'
      ? e
      : e instanceof Error
        ? e.message
        : t('skills.detail.loadError')
    console.error('Failed to load skill:', e)
  } finally {
    loading.value = false
  }
}

watch(skillId, () => { void load() }, { immediate: true })

// Your level: the best credential's Bloom rank against the level the skill aims for.
const bloom = useSkillBloom()
const { canAssess } = useSkillAssessment(() => skillId.value)
const levelName = (level: string | number) => t(`common.bloom.${bloomName(typeof level === 'number' ? level : bloomRank(level))}`)
const claimRank = (vc: VerifiableCredential) => {
  const claim = extractSkillClaim(vc.credentialSubject)
  return claim ? Math.min(5, Math.max(0, Math.round(claim.level))) : null
}
const earnedRank = computed(() => (bestCredential.value ? claimRank(bestCredential.value) : null))
const levelAction = computed(() => {
  if (!canAssess.value) return { label: t('skills.next.findCourse'), run: () => router.push({ path: '/courses', query: { skillId: skillId.value } }) }
  const label = earnedRank.value !== null && earnedRank.value < 5 ? t('skills.detail.assessNext') : t('skills.next.takeAssessment')
  return { label, run: () => router.push(`/assessment/${skillId.value}`) }
})

function goToSkill(id: string) {
  router.push(`/skills/${id}`)
}


const relationLabels: Record<string, string> = {
  related: t('skills.detail.relation.related'),
  complementary: t('skills.detail.relation.complementary'),
  alternative: t('skills.detail.relation.alternative'),
}

function back() { useSkillAtlas().returnToAtlas(router) }
usePhoneTopBar(() => ({ back }))
</script>

<template>
  <div>
    <!-- Back button -->
    <button
      class="page-back mb-6 inline-flex items-center gap-1.5 text-xs text-muted-foreground hover:text-foreground transition-colors"
      @click="back"
    >
      <svg class="w-3.5 h-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
        <path stroke-linecap="round" stroke-linejoin="round" d="M15 19l-7-7 7-7" />
      </svg>
      {{ $t('skills.detail.back') }}
    </button>

    <!-- Loading skeleton -->
    <div v-if="loading" class="animate-pulse space-y-6">
      <!-- Header card skeleton -->
      <div class="card p-5">
        <div class="flex items-start justify-between gap-4">
          <div class="min-w-0 flex-1 space-y-3">
            <div class="flex items-center gap-3">
              <div class="h-7 w-56 rounded bg-muted" />
              <div class="h-5 w-20 rounded-full bg-muted" />
            </div>
            <div class="h-4 w-full max-w-md rounded bg-muted/50" />
            <div class="flex gap-3">
              <div class="h-7 w-28 rounded-full bg-muted/30" />
              <div class="h-7 w-24 rounded-full bg-muted/30" />
              <div class="h-7 w-20 rounded-full bg-muted/30" />
            </div>
          </div>
          <div class="text-end space-y-2 shrink-0">
            <div class="h-8 w-16 rounded bg-muted ms-auto" />
            <div class="h-3 w-20 rounded bg-muted/50 ms-auto" />
            <div class="h-5 w-16 rounded-full bg-muted/30 ms-auto" />
          </div>
        </div>
      </div>

      <!-- 2-col grid skeleton -->
      <div class="grid grid-cols-1 sm:grid-cols-2 gap-4">
        <div class="card p-5 space-y-3">
          <div class="h-4 w-28 rounded bg-muted" />
          <div v-for="i in 3" :key="i" class="h-10 rounded-lg bg-muted/30" />
        </div>
        <div class="card p-5 space-y-3">
          <div class="h-4 w-24 rounded bg-muted" />
          <div v-for="i in 2" :key="i" class="h-10 rounded-lg bg-muted/30" />
        </div>
      </div>

      <!-- Evidence list skeleton -->
      <div class="card p-5 space-y-3">
        <div class="h-4 w-36 rounded bg-muted" />
        <div v-for="i in 3" :key="i" class="rounded-lg bg-muted/20 p-4 space-y-3">
          <div class="flex items-center justify-between">
            <div class="h-5 w-20 rounded-full bg-muted/40" />
            <div class="h-5 w-12 rounded bg-muted/40" />
          </div>
          <div class="grid grid-cols-3 gap-4">
            <div class="space-y-1">
              <div class="h-2.5 w-14 rounded bg-muted/30" />
              <div class="h-4 w-10 rounded bg-muted/40" />
            </div>
            <div class="space-y-1">
              <div class="h-2.5 w-10 rounded bg-muted/30" />
              <div class="h-4 w-10 rounded bg-muted/40" />
            </div>
            <div class="space-y-1">
              <div class="h-2.5 w-8 rounded bg-muted/30" />
              <div class="h-4 w-20 rounded bg-muted/40" />
            </div>
          </div>
        </div>
      </div>
    </div>

    <!-- Error state -->
    <div v-else-if="error" class="card p-8">
      <div class="flex flex-col items-center text-center gap-3">
        <div class="flex h-12 w-12 items-center justify-center rounded-full bg-error/10">
          <svg class="w-6 h-6 text-error" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.5">
            <path stroke-linecap="round" stroke-linejoin="round" d="M12 9v3.75m-9.303 3.376c-.866 1.5.217 3.374 1.948 3.374h14.71c1.73 0 2.813-1.874 1.948-3.374L13.949 3.378c-.866-1.5-3.032-1.5-3.898 0L2.697 16.126zM12 15.75h.007v.008H12v-.008z" />
          </svg>
        </div>
        <div>
          <p class="text-sm font-medium text-foreground">{{ $t('skills.detail.loadError') }}</p>
          <p class="text-xs text-muted-foreground mt-1">{{ error }}</p>
        </div>
        <button
          class="mt-2 inline-flex items-center gap-1.5 text-xs text-muted-foreground hover:text-foreground transition-colors"
          @click="useSkillAtlas().returnToAtlas(router)"
        >
          <svg class="w-3.5 h-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
            <path stroke-linecap="round" stroke-linejoin="round" d="M15 19l-7-7 7-7" />
          </svg>
          {{ $t('skills.detail.backToSkills') }}
        </button>
      </div>
    </div>

    <template v-else-if="detail">
      <!-- Skill header card -->
      <div class="card p-5">
        <div class="flex items-start justify-between gap-4">
          <div class="min-w-0 flex-1">
            <h1 class="mb-2 text-xl font-bold text-foreground">
              {{ detail.skill.name }}
            </h1>
            <p v-if="detail.skill.description" class="text-sm text-muted-foreground mb-3 max-w-2xl">
              {{ detail.skill.description }}
            </p>

            <!-- Your level against the level this skill aims for -->
            <section class="my-4 max-w-xl rounded-xl border border-border bg-muted/30 p-4" data-testid="skill-your-level">
              <h2 class="mb-3 text-sm font-semibold text-foreground">{{ $t('skills.bloomSteps.yourLevel') }}</h2>
              <BloomSteps :earned="earnedRank" :aim="bloomRank(detail.skill.bloom_level)" />
              <div class="mt-4 flex flex-wrap items-center gap-3">
                <AppButton size="sm" @click="levelAction.run()">{{ levelAction.label }}</AppButton>
                <span v-if="canAssess && relatedCourses.length" class="text-xs text-muted-foreground">{{ $t('skills.detail.orCourse') }}</span>
              </div>
            </section>

            <!-- Stat pills -->
            <div class="mt-3 flex flex-wrap items-center gap-3">
              <span
                v-if="detail.skill.subject_field_name"
                class="inline-flex items-center gap-1.5 rounded-full bg-muted/30 px-3 py-1 text-xs"
              >
                <svg class="w-3.5 h-3.5 text-muted-foreground" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M19 11H5m14 0a2 2 0 012 2v6a2 2 0 01-2 2H5a2 2 0 01-2-2v-6a2 2 0 012-2m14 0V9a2 2 0 00-2-2M5 11V9a2 2 0 012-2m0 0V5a2 2 0 012-2h6a2 2 0 012 2v2M7 7h10" />
                </svg>
                {{ detail.skill.subject_field_name }}
              </span>
              <span
                v-if="detail.skill.subject_name"
                class="inline-flex items-center gap-1.5 rounded-full bg-muted/30 px-3 py-1 text-xs"
              >
                <svg class="w-3.5 h-3.5 text-muted-foreground" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M12 6.253v13m0-13C10.832 5.477 9.246 5 7.5 5S4.168 5.477 3 6.253v13C4.168 18.477 5.754 18 7.5 18s3.332.477 4.5 1.253m0-13C13.168 5.477 14.754 5 16.5 5c1.747 0 3.332.477 4.5 1.253v13C19.832 18.477 18.247 18 16.5 18c-1.746 0-3.332.477-4.5 1.253" />
                </svg>
                {{ detail.skill.subject_name }}
              </span>
              <span class="inline-flex items-center gap-1.5 rounded-full bg-muted/30 px-3 py-1 text-xs">
                <svg class="w-3.5 h-3.5 text-muted-foreground" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M3 13.125C3 12.504 3.504 12 4.125 12h2.25c.621 0 1.125.504 1.125 1.125v6.75C7.5 20.496 6.996 21 6.375 21h-2.25A1.125 1.125 0 013 19.875v-6.75zM9.75 8.625c0-.621.504-1.125 1.125-1.125h2.25c.621 0 1.125.504 1.125 1.125v11.25c0 .621-.504 1.125-1.125 1.125h-2.25a1.125 1.125 0 01-1.125-1.125V8.625zM16.5 4.125c0-.621.504-1.125 1.125-1.125h2.25C20.496 3 21 3.504 21 4.125v15.75c0 .621-.504 1.125-1.125 1.125h-2.25a1.125 1.125 0 01-1.125-1.125V4.125z" />
                </svg>
                {{ levelName(detail.skill.bloom_level) }}
              </span>
            </div>
          </div>

        </div>
      </div>

      <!-- Prerequisites & Dependents -->
      <div class="grid grid-cols-1 sm:grid-cols-2 gap-4 mt-6">
        <!-- Prerequisites -->
        <div class="card p-5">
          <h2 class="text-sm font-semibold text-foreground mb-3">
            {{ $t('skills.detail.prerequisites') }}
            <span class="text-muted-foreground font-normal ms-1">
              ({{ detail.prerequisites.length }})
            </span>
          </h2>
          <p v-if="detail.prerequisites.length === 0" class="text-xs text-muted-foreground italic">
            {{ $t('skills.detail.noPrerequisites') }}
          </p>
          <div v-else class="space-y-1">
            <div
              v-for="prereq in detail.prerequisites"
              :key="prereq.id"
              class="flex items-center justify-between rounded-lg px-3 py-2.5 cursor-pointer transition-all hover:bg-muted/40"
              @click="goToSkill(prereq.id)"
            >
              <div class="flex items-center gap-2 min-w-0">
                <svg class="w-3.5 h-3.5 text-muted-foreground flex-shrink-0" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M9 5l7 7-7 7" />
                </svg>
                <span class="text-sm truncate">{{ prereq.name }}</span>
              </div>
              <BloomSteps class="shrink-0" size="sm" :earned="bloom.earned(prereq.id)" :aim="bloomRank(prereq.bloom_level)" />
            </div>
          </div>
        </div>

        <!-- Dependents -->
        <div class="card p-5">
          <h2 class="text-sm font-semibold text-foreground mb-3">
            {{ $t('skills.detail.dependents') }}
            <span class="text-muted-foreground font-normal ms-1">
              ({{ detail.dependents.length }})
            </span>
          </h2>
          <p v-if="detail.dependents.length === 0" class="text-xs text-muted-foreground italic">
            {{ $t('skills.detail.noDependents') }}
          </p>
          <div v-else class="space-y-1">
            <div
              v-for="dep in detail.dependents"
              :key="dep.id"
              class="flex items-center justify-between rounded-lg px-3 py-2.5 cursor-pointer transition-all hover:bg-muted/40"
              @click="goToSkill(dep.id)"
            >
              <div class="flex items-center gap-2 min-w-0">
                <svg class="w-3.5 h-3.5 text-muted-foreground flex-shrink-0" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M9 5l7 7-7 7" />
                </svg>
                <span class="text-sm truncate">{{ dep.name }}</span>
              </div>
              <BloomSteps class="shrink-0" size="sm" :earned="bloom.earned(dep.id)" :aim="bloomRank(dep.bloom_level)" />
            </div>
          </div>
        </div>
      </div>

      <!-- Related Skills -->
      <div v-if="detail.related.length > 0" class="card p-5 mt-6">
        <h2 class="text-sm font-semibold text-foreground mb-3">
          {{ $t('skills.detail.related') }}
          <span class="text-muted-foreground font-normal ms-1">
            ({{ detail.related.length }})
          </span>
        </h2>
        <div class="space-y-1">
          <div
            v-for="rel in detail.related"
            :key="rel.skill_id"
            class="flex items-center justify-between rounded-lg px-3 py-2.5 cursor-pointer transition-all hover:bg-muted/40"
            @click="goToSkill(rel.skill_id)"
          >
            <div class="flex flex-wrap items-center gap-x-3 gap-y-1 min-w-0">
              <span class="text-sm truncate">{{ rel.skill_name }}</span>
              <BloomSteps size="sm" :earned="bloom.earned(rel.skill_id)" :aim="bloomRank(rel.bloom_level)" />
            </div>
            <span class="text-xs text-muted-foreground">
              {{ relationLabels[rel.relation_type] ?? rel.relation_type }}
            </span>
          </div>
        </div>
      </div>

      <!-- Related content — ordered by goal alignment, then recency -->
      <div v-if="hasRelatedContent" class="mt-6">
        <h2 class="text-sm font-semibold text-foreground mb-3">
          {{ $t('skills.detail.relatedContent') }}
        </h2>

        <!-- Courses & tutorials that teach this skill -->
        <div v-if="relatedCourses.length > 0" class="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
          <CourseCard v-for="c in relatedCourses" :key="c.id" :course="c" />
        </div>

        <!-- Opinions in this subject field -->
        <div v-if="relatedOpinions.length > 0" class="card p-5 mt-4">
          <h3 class="text-xs font-semibold uppercase tracking-wider text-muted-foreground mb-3">
            {{ $t('skills.detail.relatedOpinions') }}
          </h3>
          <div class="space-y-1">
            <router-link
              v-for="op in relatedOpinions"
              :key="op.id"
              :to="`/discussions/legacy/${op.id}`"
              class="flex items-center gap-2 rounded-lg px-3 py-2.5 transition-all hover:bg-muted/40"
            >
              <svg class="w-4 h-4 text-primary/60 flex-shrink-0" fill="currentColor" viewBox="0 0 24 24"><path d="M8 5v14l11-7z" /></svg>
              <span class="text-sm truncate text-foreground">{{ op.title }}</span>
            </router-link>
          </div>
        </div>
      </div>

      <!-- Your credentials for this skill -->
      <div class="card p-5 mt-6">
        <h2 class="text-sm font-semibold text-foreground mb-3">{{ $t('skills.detail.yourCredentials') }}</h2>
        <EmptyState illustration="award"
          v-if="myCredentials.length === 0"
          :title="$t('skills.detail.credEmptyTitle')"
          :description="$t('skills.detail.credEmptyBody')"
        />
        <div v-else class="space-y-3">
          <div
            v-for="vc in myCredentials"
            :key="vc.id ?? issuerDid(vc.issuer) + vc.validFrom"
            class="rounded-lg bg-muted/30 p-4"
          >
            <div class="flex items-center justify-between mb-2 gap-3">
              <div class="min-w-0">
                <BloomSteps class="mb-1" size="sm" :earned="claimRank(vc)" />
                <p class="text-xs text-muted-foreground">
                  {{ $t('skills.detail.scorePct', { percent: ((extractSkillClaim(vc.credentialSubject)?.score ?? 0) * 100).toFixed(0) }) }}
                </p>
              </div>
              <span class="text-xs text-muted-foreground font-mono">
                {{ vc.validFrom.slice(0, 10) }}
              </span>
            </div>
            <div class="flex flex-wrap items-center gap-1.5 text-[10px]">
              <AppBadge v-if="vc.witness" variant="success">{{ $t('common.status.verified') }}</AppBadge>
              <AppBadge variant="secondary">{{ $t(kindOfType(vc.type).label) }}</AppBadge>
              <details v-if="vc.witness" class="text-[10px]">
                <summary class="cursor-pointer text-muted-foreground">{{ $t('common.advanced.toggle') }}</summary>
                <span class="text-muted-foreground font-mono">
                  {{ $t('skills.detail.receipt') }} {{ vc.witness.tx_hash.slice(0, 12) }}…
                </span>
              </details>
            </div>
          </div>
        </div>
        <p v-if="earnedRank !== null" class="mt-3 text-xs text-muted-foreground">
          {{ $t('skills.detail.highest', { level: levelName(earnedRank) }) }}
        </p>
      </div>
    </template>
  </div>
</template>

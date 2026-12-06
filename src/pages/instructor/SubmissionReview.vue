<script setup lang="ts">
// Review one pending IRL submission: inspect the payload, score it
// (0–100 in the UI, 0–1 on the wire), rate each declared skill, and
// leave feedback. Wraps the existing `irl_post_review` command.
import { computed, onMounted, ref } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useLocalApi } from '@/composables/useLocalApi'
import { AppButton, AppBadge, EmptyState, StatusBadge } from '@/components/ui'
import AttemptReview from '@/components/course/AttemptReview.vue'
import PluginHost from '@/components/plugin/PluginHost.vue'
import type { Element, InstalledPlugin, IrlSubmission, PluginManifest } from '@/types'
import { newestPerPlugin } from '@/utils/pluginVersion'

const { invoke } = useLocalApi()
const route = useRoute()
const router = useRouter()

const submissionId = route.params.id as string
const courseId = computed(() => typeof route.query.course === 'string' ? route.query.course : undefined)

const submission = ref<IrlSubmission | null>(null)
const pluginManifest = ref<PluginManifest | null>(null)
/** The reviewing plugin as installed here: its newest version reviews. */
const reviewPlugin = ref<InstalledPlugin | null>(null)
const loading = ref(true)
const error = ref('')

// A plugin that declares the `instructor_review` capability renders its OWN
// review surface (mounted below in `mode: 'review'`); everything else falls
// back to the generic JSON-dump + scoring form.
const usesPluginReviewUi = computed(() =>
  pluginManifest.value?.capabilities?.includes('instructor_review') ?? false,
)

// Synthetic element that feeds the submitted work to the plugin's review UI as
// its `init` content, keyed by the submission id.
const reviewElement = computed<Element | null>(() => {
  const s = submission.value
  if (!s) return null
  let payload: unknown = s.submission_json
  try {
    payload = JSON.parse(s.submission_json)
  } catch {
    /* leave as raw string */
  }
  let skills: unknown = []
  try {
    skills = JSON.parse(s.skills_json)
  } catch {
    /* default to [] */
  }
  return {
    id: s.id,
    chapter_id: '',
    title: 'review',
    element_type: 'plugin',
    content_cid: null,
    content_inline: JSON.stringify({ submission: payload, skills }),
    position: 0,
    duration_seconds: null,
    plugin_id: s.plugin_id,
    plugin_min_version: reviewPlugin.value?.version ?? null,
  }
})

function onReviewPosted() {
  router.replace('/instructor/inbox')
}

const scorePct = ref(80)
const feedback = ref('')
const skillRatings = ref<Record<string, number>>({})
const submitting = ref(false)

const declaredSkills = computed<string[]>(() => {
  try {
    const parsed = JSON.parse(submission.value?.skills_json ?? '[]')
    return Array.isArray(parsed) ? parsed.map(String) : []
  } catch {
    return []
  }
})

const prettyPayload = computed(() => {
  try {
    return JSON.stringify(JSON.parse(submission.value?.submission_json ?? ''), null, 2)
  } catch {
    return submission.value?.submission_json ?? ''
  }
})

onMounted(async () => {
  if (courseId.value) return
  try {
    submission.value = await invoke<IrlSubmission | null>('irl_get_submission', { submissionId, claimIfUnassigned: true })
    for (const s of declaredSkills.value) skillRatings.value[s] = 0.8
    // Load the submitting plugin's manifest to decide whether it renders its
    // own review UI. Best-effort — fall back to the native form on failure.
    const id = submission.value?.plugin_id
    if (id) {
      const installed = await invoke<InstalledPlugin[]>('plugin_list').catch(() => [])
      reviewPlugin.value = newestPerPlugin(installed).find(p => p.plugin_id === id) ?? null
      if (reviewPlugin.value) {
        pluginManifest.value = await invoke<PluginManifest>('plugin_get_manifest', {
          pluginCid: reviewPlugin.value.plugin_cid,
        }).catch(() => null)
      }
    }
  } catch (e) {
    error.value = String(e)
  } finally {
    loading.value = false
  }
})

async function postReview() {
  submitting.value = true
  error.value = ''
  try {
    await invoke('irl_post_review', {
      submissionId,
      score: Math.min(100, Math.max(0, scorePct.value)) / 100,
      feedback: feedback.value.trim(),
      skillRatingsJson: JSON.stringify(skillRatings.value),
    })
    router.replace('/instructor/inbox')
  } catch (e) {
    error.value = String(e)
  } finally {
    submitting.value = false
  }
}
</script>

<template>
  <AttemptReview v-if="courseId" :key="route.fullPath" :course-id="courseId" :attempt-id="String(route.params.id)" />
  <div v-else class="max-w-3xl space-y-6">
    <div>
      <p class="text-xs uppercase tracking-wide text-muted-foreground">{{ $t('instructor.submissionReview.eyebrow') }}</p>
      <h1 class="text-2xl font-bold text-foreground">{{ $t('instructor.submissionReview.title') }}</h1>
    </div>

    <div v-if="loading" class="h-64 animate-pulse rounded-xl bg-muted-foreground/8" />

    <EmptyState
      v-else-if="!submission"
      :title="$t('instructor.submissionReview.notFoundTitle')"
      :description="$t('instructor.submissionReview.notFoundDesc')"
    />

    <template v-else>
      <div class="rounded-xl border border-border bg-card p-5 space-y-3">
        <div class="flex flex-wrap items-center gap-2 text-sm">
          <StatusBadge :status="submission.status" />
          <span class="text-muted-foreground">{{ $t('instructor.submissionReview.from') }}</span>
          <code class="text-xs text-muted-foreground">{{ submission.learner_did.slice(0, 32) }}…</code>
          <span class="ms-auto text-xs text-muted-foreground">{{ submission.created_at.slice(0, 16) }}</span>
        </div>
        <div v-if="declaredSkills.length" class="flex flex-wrap gap-1.5">
          <AppBadge v-for="s in declaredSkills" :key="s" size="xs">{{ s }}</AppBadge>
        </div>
        <div>
          <p class="mb-1 text-xs font-medium text-muted-foreground">{{ $t('instructor.submissionReview.submittedWork') }}</p>
          <pre class="max-h-80 overflow-auto rounded-lg bg-muted/20 p-3 font-mono text-xs">{{ prettyPayload }}</pre>
        </div>
      </div>

      <!-- Plugin-rendered review UI (mode: 'review') for plugins that declare
           the instructor_review capability. -->
      <div
        v-if="submission.status === 'pending' && usesPluginReviewUi && reviewElement"
        class="rounded-xl border border-border bg-card p-5 space-y-3"
      >
        <h2 class="text-sm font-semibold text-foreground">{{ $t('instructor.submissionReview.yourReview') }}</h2>
        <div class="h-[32rem] min-h-0 overflow-hidden rounded-lg border border-border">
          <PluginHost
            :element="reviewElement"
            mode="review"
            :review-submission-id="submission.id"
            @complete="onReviewPosted"
          />
        </div>
      </div>

      <div
        v-else-if="submission.status === 'pending'"
        class="rounded-xl border border-border bg-card p-5 space-y-4"
      >
        <h2 class="text-sm font-semibold text-foreground">{{ $t('instructor.submissionReview.yourReview') }}</h2>

        <div>
          <label class="mb-1 block text-xs font-medium text-muted-foreground">
            {{ $t('instructor.submissionReview.scoreLabel', { percent: scorePct }) }}
          </label>
          <input v-model.number="scorePct" type="range" min="0" max="100" step="5" class="w-full">
        </div>

        <div v-if="declaredSkills.length" class="space-y-2">
          <p class="text-xs font-medium text-muted-foreground">{{ $t('instructor.submissionReview.perSkillRatings') }}</p>
          <div v-for="s in declaredSkills" :key="s" class="flex items-center gap-3">
            <span class="w-48 truncate text-sm text-foreground">{{ s }}</span>
            <input
              v-model.number="skillRatings[s]"
              type="range"
              min="0"
              max="1"
              step="0.05"
              class="flex-1"
            >
            <span class="w-10 text-end text-xs text-muted-foreground">
              {{ Math.round((skillRatings[s] ?? 0) * 100) }}%
            </span>
          </div>
        </div>

        <div>
          <label class="mb-1 block text-xs font-medium text-muted-foreground">{{ $t('instructor.submissionReview.feedback') }}</label>
          <textarea
            v-model="feedback"
            rows="4"
            class="w-full rounded-md border border-border bg-background px-3 py-2 text-sm"
            :placeholder="$t('instructor.submissionReview.feedbackPlaceholder')"
          />
        </div>

        <p v-if="error" class="text-sm text-error">{{ error }}</p>

        <div class="flex gap-2">
          <AppButton :loading="submitting" @click="postReview">{{ $t('instructor.submissionReview.postReview') }}</AppButton>
          <AppButton variant="ghost" @click="router.back()">{{ $t('common.actions.cancel') }}</AppButton>
        </div>
      </div>

      <div v-else class="rounded-xl border border-border bg-card p-5 space-y-2">
        <h2 class="text-sm font-semibold text-foreground">{{ $t('instructor.submissionReview.reviewed') }}</h2>
        <p class="text-sm text-foreground">
          {{ $t('instructor.submissionReview.finalScore') }} {{ submission.score === null ? '—' : `${Math.round(submission.score * 100)}%` }}
        </p>
        <p v-if="submission.feedback" class="text-sm text-muted-foreground">{{ submission.feedback }}</p>
      </div>
    </template>
  </div>
</template>

<script setup lang="ts">
// Unified instructor inbox: pending IRL-review submissions + classroom
// join requests, oldest first.
import { formatDateTime } from '@/utils/formatDateTime'
import { computed, onMounted, ref, watch } from 'vue'
import { useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { useLearnerName } from '@/composables/useLearnerName'
import { useProfiles } from '@/composables/useProfiles'
import { emitSubmissionWaitingReview } from '@/composables/useAutomationEvents'
import ReviewQueueLink from '@/components/course/ReviewQueueLink.vue'
import { AppButton, AppTabs, AppTextarea, EmptyState, MotionList } from '@/components/ui'
import type {
  Course,
  CourseStaffMembership,
  CourseCompletionBinding,
  CourseCompletionEndorsement,
  InboxItem,
} from '@/types'

const { invoke } = useLocalApi()
const router = useRouter()
const { t } = useI18n()
const learnerName = useLearnerName()
const { activeProfile } = useProfiles()

const courses = ref<CourseStaffMembership[]>([])
const localCourses = ref<Record<string, Course>>({})
const course = computed({
  get: () => typeof router.currentRoute?.value.query.course === 'string' ? router.currentRoute.value.query.course : '',
  set: (value: string) => { void router.replace({ query: { ...router.currentRoute.value.query, course: value || undefined } }) },
})
const queueError = ref('')
const items = ref<InboxItem[]>([])
const loading = ref(true)
const activeTab = ref('all')
const endorsementRequestJson = ref('')
const reviewedBinding = ref<CourseCompletionBinding | null>(null)
const reviewedCourseDocument = ref<string | null>(null)
const signedEndorsement = ref<CourseCompletionEndorsement | null>(null)
const endorsementError = ref('')
const endorsementMessage = ref('')
const endorsementSigning = ref(false)

/** The reviewed request's course title, from this device's copy or a staff row. */
const reviewedCourseTitle = computed(() => {
  const id = reviewedBinding.value?.course_id
  if (!id) return ''
  return localCourses.value[id]?.title ?? courses.value.find(row => row.course_id === id)?.course_title ?? ''
})
/** The network named in words: the open wallet's network or another one; the id stays under Exact IDs. */
const reviewedNetworkLabel = computed(() => {
  const id = reviewedBinding.value?.network_id
  if (!id) return ''
  return id === activeProfile.value?.network_id
    ? t('instructor.inbox.endorsementNetworkThis')
    : t('instructor.inbox.endorsementNetworkOther')
})
const signedEndorsementJson = computed(() => signedEndorsement.value
  ? JSON.stringify(signedEndorsement.value, null, 2)
  : '')

/** The course a queued item belongs to: the local copy when there is one, else its staff row. */
function queueCourse(item: InboxItem) {
  const id = item.review_course_id ?? item.course_id
  if (!id) return null
  return localCourses.value[id] ?? { id, title: courses.value.find(row => row.course_id === id)?.course_title ?? null }
}

const scoped = computed(() => items.value.filter(item => !course.value || (item.course_id ?? item.review_course_id) === course.value))

const tabs = computed(() => [
  { key: 'all', label: t('instructor.inbox.tabAll'), count: scoped.value.length },
  { key: 'irl_submission', label: t('instructor.inbox.tabSubmissions'), count: scoped.value.filter(i => i.kind === 'irl_submission').length },
  { key: 'join_request', label: t('instructor.inbox.tabJoinRequests'), count: scoped.value.filter(i => i.kind === 'join_request').length },
])

const visible = computed(() =>
  scoped.value.filter(i => activeTab.value === 'all' || i.kind === activeTab.value),
)

onMounted(refresh)

async function refresh() {
  loading.value = true
  queueError.value = ''
  try {
    const [queue, memberships, local] = await Promise.all([
      invoke<InboxItem[]>('instructor_inbox'), invoke<CourseStaffMembership[]>('course_staff_list_my_courses'),
      invoke<Course[]>('list_courses', { status: null }).catch(() => [] as Course[]),
    ])
    items.value = queue
    courses.value = memberships
    localCourses.value = Object.fromEntries(local.map(row => [row.id, row]))
    const pendingSubmissions = queue.filter((i) => i.kind === 'irl_submission')
    if (pendingSubmissions.length > 0) {
      const ids = pendingSubmissions.map((i) => i.id).sort().join(',')
      void emitSubmissionWaitingReview({
        pendingCount: pendingSubmissions.length,
        topic: pendingSubmissions[0]?.title ?? '',
        dedupeKey: `instructor-inbox:${ids}`,
      }).catch(() => {})
    }
  } catch (cause) {
    items.value = []
    courses.value = []
    queueError.value = String(cause)
  } finally {
    loading.value = false
  }
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function isCompletionBinding(value: unknown): value is CourseCompletionBinding {
  if (!isRecord(value) || !Array.isArray(value.evidence)) return false
  return value.format_version === 1
    && typeof value.network_id === 'string'
    && typeof value.subject_did === 'string'
    && typeof value.course_id === 'string'
    && typeof value.course_document_cid === 'string'
    && typeof value.course_document_version === 'number'
    && Number.isInteger(value.course_document_version)
    && typeof value.completion_root === 'string'
    && (value.witness_tx_hash === undefined
      || value.witness_tx_hash === null
      || typeof value.witness_tx_hash === 'string')
    && value.evidence.every(item => isRecord(item)
      && typeof item.kind === 'string'
      && typeof item.format_version === 'number'
      && Number.isInteger(item.format_version)
      && typeof item.id === 'string'
      && typeof item.digest === 'string')
}

watch(endorsementRequestJson, () => {
  reviewedBinding.value = null
  reviewedCourseDocument.value = null
  signedEndorsement.value = null
  endorsementError.value = ''
  endorsementMessage.value = ''
})

function reviewEndorsementRequest() {
  endorsementError.value = ''
  endorsementMessage.value = ''
  try {
    const parsed: unknown = JSON.parse(endorsementRequestJson.value)
    if (!isCompletionBinding(parsed)) {
      throw new Error(t('instructor.inbox.endorsementInvalidRequest'))
    }
    if (isRecord(parsed) && parsed.course_document_json !== undefined && typeof parsed.course_document_json !== 'string') {
      throw new Error(t('instructor.inbox.endorsementInvalidRequest'))
    }
    const { course_document_json, ...binding } = parsed as CourseCompletionBinding & { course_document_json?: string }
    reviewedCourseDocument.value = course_document_json ?? null
    reviewedBinding.value = binding
    void learnerName.ensure(binding.subject_did)
  } catch (error) {
    endorsementError.value = String(error)
  }
}

async function signEndorsementRequest() {
  if (!reviewedBinding.value) return
  endorsementSigning.value = true
  endorsementError.value = ''
  endorsementMessage.value = ''
  try {
    signedEndorsement.value = await invoke<CourseCompletionEndorsement>(
      'sign_course_completion_endorsement',
      { binding: reviewedBinding.value, courseDocumentJson: reviewedCourseDocument.value },
    )
    endorsementMessage.value = t('instructor.inbox.endorsementSigned')
  } catch (error) {
    endorsementError.value = String(error)
  } finally {
    endorsementSigning.value = false
  }
}

async function copySignedEndorsement() {
  if (!signedEndorsementJson.value) return
  try {
    await navigator.clipboard.writeText(signedEndorsementJson.value)
    endorsementMessage.value = t('instructor.inbox.endorsementCopied')
  } catch (error) {
    endorsementError.value = t('instructor.inbox.endorsementCopyFailed', { error: String(error) })
  }
}
</script>

<template>
  <div class="space-y-6">
    <div>
      <h1 class="page-title">{{ $t('instructor.inbox.title') }}</h1>
      <p class="mt-1 text-sm text-muted-foreground">
        {{ $t('instructor.inbox.subtitle') }}
      </p>
    </div>

    <p v-if="queueError" role="alert">{{ queueError }}</p>
    <div class="flex flex-wrap items-end gap-2">
      <label class="grid min-w-0 flex-1 basis-48 gap-1 text-sm sm:max-w-sm">{{ $t('instructor.workspace.course') }}
        <select v-model="course" class="w-full min-w-0 rounded-lg border border-border bg-card p-2">
          <option value="">{{ $t('instructor.workspace.allCourses') }}</option>
          <option v-for="row in courses" :key="row.course_id" :value="row.course_id">{{ row.course_title }}</option>
        </select>
      </label>
      <AppButton variant="outline" size="sm" class="min-h-10 shrink-0" :disabled="loading" @click="refresh">{{ $t('instructor.workspace.refresh') }}</AppButton>
    </div>
    <AppTabs v-model="activeTab" :tabs="tabs" />

    <div v-if="loading" class="space-y-2">
      <div v-for="i in 3" :key="i" class="h-16 animate-pulse rounded-lg bg-muted-foreground/8" />
    </div>

    <EmptyState
      illustration="inbox"
      v-else-if="!visible.length && !queueError"
      :title="$t('instructor.inbox.emptyTitle')"
      :description="$t('instructor.inbox.emptyDesc')"
    >
      <template #action>
        <AppButton variant="outline" @click="router.push('/instructor/courses')">{{ $t('instructor.myCourses.title') }}</AppButton>
      </template>
    </EmptyState>

    <MotionList v-else-if="visible.length" appear class="space-y-2">
      <template v-for="item in visible" :key="item.kind + item.id">
        <ReviewQueueLink v-if="item.kind === 'irl_submission'" :item="item" :course="queueCourse(item)" />
        <button v-else class="pressable flex w-full flex-wrap items-center gap-3 rounded-xl border border-border bg-card p-4 text-start hover:border-primary/50" @click="router.push('/classrooms/' + item.target_id)">
          <span class="min-w-0 flex-1">
            <strong class="block truncate text-sm">{{ item.title }}</strong>
            <span v-if="item.subtitle" class="block truncate text-xs text-muted-foreground">{{ item.subtitle }}</span>
          </span>
          <time :datetime="item.created_at" class="text-xs text-muted-foreground">{{ formatDateTime(item.created_at, $i18n.locale) }}</time>
        </button>
      </template>
    </MotionList>
    <section class="rounded-xl border border-border bg-card p-5 space-y-4">
      <div>
        <h2 class="font-semibold text-foreground">{{ $t('instructor.inbox.endorsementTitle') }}</h2>
        <p class="mt-1 text-sm text-muted-foreground">{{ $t('instructor.inbox.endorsementDescription') }}</p>
      </div>
      <AppTextarea
        v-model="endorsementRequestJson"
        :label="$t('instructor.inbox.endorsementRequestLabel')"
        :placeholder="$t('instructor.inbox.endorsementRequestPlaceholder')"
        :rows="6"
      />
      <AppButton
        size="sm"
        :disabled="!endorsementRequestJson.trim()"
        @click="reviewEndorsementRequest"
      >
        {{ $t('instructor.inbox.endorsementReview') }}
      </AppButton>

      <div v-if="reviewedBinding" class="rounded-lg border border-border/70 bg-background/50 p-4 space-y-3">
        <h3 class="text-sm font-semibold text-foreground">{{ $t('instructor.inbox.endorsementFactsTitle') }}</h3>
        <dl class="grid gap-3 text-sm sm:grid-cols-2">
          <div><dt class="text-xs text-muted-foreground">{{ $t('instructor.inbox.endorsementLearner') }}</dt><dd class="font-medium text-foreground">{{ learnerName.of(reviewedBinding.subject_did) }}</dd></div>
          <div><dt class="text-xs text-muted-foreground">{{ $t('instructor.inbox.endorsementCourseName') }}</dt><dd class="font-medium text-foreground">{{ reviewedCourseTitle || $t('instructor.inbox.endorsementCourseUnknown') }}</dd></div>
          <div><dt class="text-xs text-muted-foreground">{{ $t('instructor.inbox.endorsementVersion') }}</dt><dd class="text-foreground">{{ reviewedBinding.course_document_version }}</dd></div>
          <div><dt class="text-xs text-muted-foreground">{{ $t('instructor.inbox.endorsementNetwork') }}</dt><dd class="text-foreground">{{ reviewedNetworkLabel }}</dd></div>
          <div><dt class="text-xs text-muted-foreground">{{ $t('instructor.inbox.endorsementEvidenceLabel') }}</dt><dd class="text-foreground">{{ $t('instructor.inbox.endorsementEvidence', { count: reviewedBinding.evidence.length }, reviewedBinding.evidence.length) }}</dd></div>
        </dl>
        <details class="rounded-lg border border-border/70 px-3 py-2">
          <summary class="cursor-pointer text-xs font-medium text-muted-foreground">{{ $t('instructor.inbox.endorsementExactIds') }}</summary>
          <dl class="mt-3 grid gap-3 text-xs">
            <div><dt class="text-muted-foreground">{{ $t('instructor.inbox.endorsementNetworkId') }}</dt><dd class="break-all font-mono text-foreground">{{ reviewedBinding.network_id }}</dd></div>
            <div><dt class="text-muted-foreground">{{ $t('instructor.inbox.endorsementSubject') }}</dt><dd class="break-all font-mono text-foreground">{{ reviewedBinding.subject_did }}</dd></div>
            <div><dt class="text-muted-foreground">{{ $t('instructor.inbox.endorsementCourse') }}</dt><dd class="break-all font-mono text-foreground">{{ reviewedBinding.course_id }}</dd></div>
            <div><dt class="text-muted-foreground">{{ $t('instructor.inbox.endorsementDocument') }}</dt><dd class="break-all font-mono text-foreground">{{ reviewedBinding.course_document_cid }}</dd></div>
            <div><dt class="text-muted-foreground">{{ $t('instructor.inbox.endorsementRoot') }}</dt><dd class="break-all font-mono text-foreground">{{ reviewedBinding.completion_root }}</dd></div>
            <div v-if="reviewedBinding.witness_tx_hash"><dt class="text-muted-foreground">{{ $t('instructor.inbox.endorsementWitness') }}</dt><dd class="break-all font-mono text-foreground">{{ reviewedBinding.witness_tx_hash }}</dd></div>
            <div>
              <dt class="text-muted-foreground">{{ $t('instructor.inbox.endorsementEvidence', { count: reviewedBinding.evidence.length }, reviewedBinding.evidence.length) }}</dt>
              <dd v-for="evidence in reviewedBinding.evidence" :key="`${evidence.kind}-${evidence.id}`" class="break-all font-mono text-foreground">{{ evidence.kind }} v{{ evidence.format_version }} · {{ evidence.id }} · {{ evidence.digest }}</dd>
            </div>
          </dl>
        </details>
        <p class="text-xs text-warning-text">{{ $t('instructor.inbox.endorsementSignWarning') }}</p>
        <AppButton :loading="endorsementSigning" @click="signEndorsementRequest">
          {{ $t('instructor.inbox.endorsementSign') }}
        </AppButton>
      </div>

      <div v-if="signedEndorsement" class="space-y-3">
        <AppTextarea
          :model-value="signedEndorsementJson"
          :label="$t('instructor.inbox.endorsementSignedLabel')"
          :rows="6"
          disabled
        />
        <AppButton size="sm" variant="secondary" @click="copySignedEndorsement">
          {{ $t('instructor.inbox.endorsementCopy') }}
        </AppButton>
      </div>
      <p v-if="endorsementMessage" class="text-sm text-success-text" role="status">{{ endorsementMessage }}</p>
      <p v-if="endorsementError" class="text-sm text-error" role="alert">{{ endorsementError }}</p>
    </section>


  </div>
</template>

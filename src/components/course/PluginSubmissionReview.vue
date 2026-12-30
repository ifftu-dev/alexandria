<script setup lang="ts">
import { computed, onMounted, ref } from 'vue'
import { useRouter } from 'vue-router'
import { AppButton, EmptyState, AppBadge, StatusBadge } from '@/components/ui'
import PluginHost from '@/components/plugin/PluginHost.vue'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { useLearnerName } from '@/composables/useLearnerName'
import { useStaffNames } from '@/composables/useStaffNames'
import type { CourseStaffMembership, CourseStaffList, Element, InstalledPlugin, IrlSubmission, PluginManifest, SkillDetail, StaffCapabilities } from '@/types'

const props = defineProps<{ submissionId: string }>()
const { invoke } = useLocalApi()
const router = useRouter()
const submission = ref<IrlSubmission>()
const viewer = ref<InstalledPlugin>()
const caps = ref<StaffCapabilities>()
const targets = ref<string[]>([])
const staffNames = useStaffNames()
const learnerName = useLearnerName()
const { t } = useI18n()
// The installed plugin's name (even when it cannot show the evidence) and the skills' names.
const pluginName = ref('')
const skillNames = ref<Record<string, string>>({})
const target = ref('')
const error = ref('')
const loading = ref(true)
const busy = ref(false)

function parse(raw?: string): unknown {
  try { return JSON.parse(raw ?? 'null') } catch { return raw }
}
function record(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}
const payload = computed(() => parse(submission.value?.submission_json))
const skills = computed(() => {
  const value = parse(submission.value?.skills_json)
  return Array.isArray(value) ? value.filter((v): v is string => typeof v === 'string') : []
})
const files = computed(() => record(payload.value) && Array.isArray(payload.value.files)
  ? payload.value.files.filter(record).filter(file => typeof file.name === 'string') : [])
const description = computed(() => {
  if (typeof payload.value === 'string') return payload.value
  if (!record(payload.value)) return ''
  const text = payload.value.comment ?? payload.value.text ?? payload.value.answer
  return typeof text === 'string' ? text : ''
})
const element = computed<Element | undefined>(() => {
  if (!submission.value || !viewer.value) return
  return { id: submission.value.id, chapter_id: '', title: viewer.value.name, element_type: 'plugin',
    content_cid: null, content_inline: JSON.stringify({ submission: payload.value, skills: skills.value }), position: 0,
    duration_seconds: null, plugin_id: submission.value.plugin_id, plugin_min_version: viewer.value.version }
})
function backToQueue() {
  return router.push({ path: '/instructor/inbox', query: submission.value?.course_id ? { course: submission.value.course_id } : {} })
}
onMounted(async () => {
  try {
    const row = await invoke<IrlSubmission | null>('irl_get_submission', { submissionId: props.submissionId, claimIfUnassigned: true })
    if (!row) return
    submission.value = row
    void learnerName.ensure(row.learner_did)
    void loadSkillNames()
    if (row.course_id) {
      const courseId = row.course_id
      const [capabilities, courses, staff] = await Promise.all([
        invoke<StaffCapabilities>('course_staff_my_capabilities', { courseId }),
        invoke<CourseStaffMembership[]>('course_staff_list_my_courses'),
        invoke<CourseStaffList | null>('course_staff_get_list', { courseId }),
      ])
      caps.value = capabilities
      const owner = courses.find(c => c.course_id === courseId)?.owner_did
      const peers = capabilities.can_manage_staff ? (staff?.payload.entries ?? []).map(m => m.staff_did) : []
      targets.value = [...new Set([...(owner ? [owner] : []), ...peers])].filter(did => did !== row.reviewer_did)
      void staffNames.ensure(targets.value)
    }
    if (!row.plugin_version) return
    const installed = await invoke<InstalledPlugin | null>('plugin_resolve', { pluginId: row.plugin_id, minVersion: row.plugin_version })
    pluginName.value = installed?.name ?? ''
    if (installed?.enabled) {
      const manifest = await invoke<PluginManifest>('plugin_get_manifest', { pluginCid: installed.plugin_cid })
      if (manifest.capabilities.includes('instructor_review')) viewer.value = installed
    }
  } catch (cause) { error.value = String(cause) }
  finally { loading.value = false }
})
async function loadSkillNames() {
  const found = await Promise.all(skills.value.map(id => invoke<SkillDetail | null>('get_skill', { skillId: id })
    .then(detail => [id, detail?.skill.name ?? ''] as const, () => [id, ''] as const)))
  skillNames.value = Object.fromEntries(found.filter(([, name]) => name))
}
async function reassign() {
  busy.value = true
  error.value = ''
  try {
    await invoke('irl_reassign_submission', { submissionId: props.submissionId, reviewerDid: target.value })
    await backToQueue()
  } catch (cause) { error.value = String(cause) }
  finally { busy.value = false }
}
</script>

<template>
  <div class="max-w-3xl space-y-4">
    <h1 class="text-2xl font-bold">{{ $t('instructor.submissionReview.title') }}</h1>
    <p v-if="error" role="alert">{{ error }}</p>
    <p v-if="loading">{{ $t('common.actions.loading') }}</p>
    <EmptyState v-else-if="!submission" illustration="inbox" :title="$t('instructor.submissionReview.notFoundTitle')">
      <template #action><RouterLink to="/instructor/inbox" class="btn btn-primary">{{ $t('instructor.inbox.title') }}</RouterLink></template>
    </EmptyState>
    <template v-else>
      <section class="space-y-3 break-words rounded-xl border border-border bg-card p-4">
        <StatusBadge :status="submission.status" />
        <p class="text-sm text-muted-foreground">{{ $t('instructor.workspace.pluginFrom', { plugin: pluginName || t('instructor.workspace.unnamedPlugin'), version: submission.plugin_version, learner: learnerName.of(submission.learner_did) }) }}</p>
        <h2 class="font-semibold">{{ $t('instructor.workspace.instructions') }}</h2>
        <p class="whitespace-pre-wrap">{{ submission.frozen_prompt || $t('instructor.workspace.unknownInstructions') }}</p>
        <h2 class="font-semibold">{{ $t('instructor.workspace.evidence') }}</h2>
        <p v-if="description" class="whitespace-pre-wrap">{{ description }}</p>
        <ul><li v-for="(file, i) in files" :key="i" class="break-all">{{ file.name }} · {{ file.mime }} <span v-if="typeof file.size === 'number'">· {{ $t('instructor.workspace.bytes', { size: file.size }) }}</span></li></ul>
        <p v-if="!description && !files.length">{{ $t('instructor.workspace.pluginEvidence') }}</p>
        <div v-if="skills.length" class="flex flex-wrap gap-1.5"><AppBadge v-for="skill in skills" :key="skill">{{ skillNames[skill] ?? t('instructor.workspace.unknownSkill') }}</AppBadge></div>
      </section>
      <div v-if="submission.status === 'pending'" class="space-y-3 rounded-xl border border-border bg-card p-4">
        <div v-if="element && caps?.can_release_grades" class="h-[32rem] overflow-hidden">
          <PluginHost :element="element" mode="review" :review-submission-id="submission.id" @complete="backToQueue" />
        </div>
        <p v-else>{{ $t(element ? 'instructor.workspace.releaseRequired' : 'instructor.workspace.missingViewer') }}</p>
        <AppButton variant="outline" @click="backToQueue">{{ $t('instructor.workspace.defer') }}</AppButton>
        <template v-if="targets.length">
          <label class="grid gap-1">{{ $t('instructor.workspace.assignTo') }}
            <select v-model="target" class="w-full rounded-lg border border-border bg-background p-2">
              <option disabled value="">{{ $t('instructor.workspace.chooseStaff') }}</option>
              <option v-for="did in targets" :key="did" :value="did">{{ staffNames.nameOf(did) }}</option>
            </select>
          </label>
          <AppButton :disabled="!target || busy" @click="reassign">{{ $t('instructor.workspace.reassign') }}</AppButton>
        </template>
      </div>
      <div v-else class="space-y-2">
        <h2>{{ $t('instructor.submissionReview.reviewed') }}</h2>
        <p>{{ $t('instructor.submissionReview.finalScore') }} {{ submission.score == null ? '—' : Math.round(submission.score * 100) + '%' }}</p>
        <p>{{ submission.feedback }}</p>
      </div>
    </template>
  </div>
</template>

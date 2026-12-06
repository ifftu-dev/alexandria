<script setup lang="ts">
import { computed, onMounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { useLocalApi } from '@/composables/useLocalApi'
import { AppButton } from '@/components/ui'
import ReviewQueueLink from '@/components/course/ReviewQueueLink.vue'
import type { CourseStaffEntry, CourseStaffList, CourseStaffMembership, InboxItem } from '@/types'

const { invoke } = useLocalApi()
const route = useRoute()
const courses = ref<CourseStaffMembership[]>([])
const courseId = ref('')
const course = computed(() => courses.value.find(row => row.course_id === courseId.value))
const members = ref<CourseStaffEntry[]>([])
const items = ref<InboxItem[]>([])
const did = ref('')
const role = ref<'teaching_assistant' | 'co_instructor'>('teaching_assistant')
const error = ref('')
const busy = ref(false)
const ready = ref(false)
const assignee = ref<Record<string, string>>({})
const reviewers = computed(() => [...new Set([course.value?.owner_did ?? '', ...members.value.map(m => m.staff_did)])].filter(Boolean))
const unassigned = computed(() => items.value.filter(item => !item.reviewer_did))
const escalations = computed(() => items.value.filter(item => item.subtitle === 'Escalated review'))
const assigned = computed(() => items.value.filter(item => item.reviewer_did && item.subtitle !== 'Escalated review'))
const isOwner = computed(() => course.value?.capabilities.role === 'owner')

onMounted(async () => {
  try {
    courses.value = await invoke<CourseStaffMembership[]>('course_staff_list_my_courses')
    courseId.value = courses.value.find(c => c.course_id === route.query.course)?.course_id ?? courses.value[0]?.course_id ?? ''
  } catch (cause) { error.value = String(cause) }
})

watch(courseId, async (id, _, invalidate) => {
  let current = true
  invalidate(() => { current = false })
  members.value = []
  items.value = []
  did.value = ''
  assignee.value = {}
  error.value = ''
  ready.value = false
  try {
    const [staff, queue] = await Promise.all([
      invoke<CourseStaffList | null>('course_staff_get_list', { courseId: id }),
      invoke<InboxItem[]>('instructor_inbox'),
    ])
    if (!current) return
    members.value = staff?.payload.entries ?? []
    items.value = queue.filter(item => (item.course_id ?? item.review_course_id) === id)
    ready.value = true
  } catch (cause) { if (current) error.value = String(cause) }
})

async function change(staffDid: string, changeTo?: { role: CourseStaffEntry['role']; canReleaseGrades: boolean }) {
  busy.value = true
  error.value = ''
  try {
    const args = { courseId: courseId.value, staffDid }
    const staff = changeTo
      ? await invoke<CourseStaffList>('course_staff_set_member', { ...args, ...changeTo })
      : await invoke<CourseStaffList>('course_staff_remove_member', args)
    members.value = staff.payload.entries
    did.value = ''
    const queue = await invoke<InboxItem[]>('instructor_inbox')
    items.value = queue.filter(item => (item.course_id ?? item.review_course_id) === courseId.value)
  } catch (cause) { error.value = String(cause) }
  finally { busy.value = false }
}

async function assign(item: InboxItem, reviewerDid: string) {
  if (busy.value || !reviewerDid) return
  busy.value = true
  error.value = ''
  try {
    if (item.review_course_id) {
      await invoke('irl_staff_review', { courseId: courseId.value, attemptId: item.target_id, action: { kind: 'assign', reviewer_did: reviewerDid } })
    } else {
      await invoke('irl_reassign_submission', { submissionId: item.target_id, reviewerDid })
    }
    item.reviewer_did = reviewerDid
    delete assignee.value[item.id]
  } catch (cause) { error.value = String(cause) }
  finally { busy.value = false }
}
</script>

<template>
  <div class="space-y-5 break-words">
    <h1 class="text-2xl font-bold">{{ $t('instructor.workspace.teachingTeam') }}</h1>
    <p v-if="error" role="alert" class="text-error">{{ error }}</p>
    <label class="grid gap-1 text-sm">{{ $t('instructor.workspace.course') }}
      <select v-model="courseId" :disabled="busy" class="rounded-lg border border-border bg-card p-2">
        <option v-for="row in courses" :key="row.course_id" :value="row.course_id">{{ row.course_title }}</option>
      </select>
    </label>
    <template v-if="course && ready">
      <section class="space-y-3 rounded-xl border border-border bg-card p-4">
        <h2 class="font-semibold">{{ $t('instructor.workspace.staff') }}</h2>
        <p class="break-all">{{ $t('instructor.workspace.owner') }} · {{ course.owner_did }}</p>
        <div v-for="member in members.filter(m => m.role !== 'owner')" :key="member.staff_did" class="space-y-2 border-t border-border pt-2">
          <p class="break-all">{{ $t('instructor.workspace.' + member.role) }} · {{ member.staff_did }}</p>
          <label v-if="member.role === 'teaching_assistant'" class="block">
            <input type="checkbox" :checked="member.can_release_grades" :disabled="!isOwner || busy" @change="change(member.staff_did, { role: member.role, canReleaseGrades: !member.can_release_grades })">
            {{ $t('instructor.workspace.releaseAuthority') }}
          </label>
          <AppButton v-if="isOwner" size="sm" variant="outline" :disabled="busy" @click="change(member.staff_did)">{{ $t('instructor.workspace.remove') }}</AppButton>
        </div>
        <form v-if="isOwner" class="flex flex-wrap items-end gap-2" @submit.prevent="change(did.trim(), { role, canReleaseGrades: false })">
          <label class="grid gap-1">{{ $t('instructor.workspace.staffDid') }}<input v-model="did" required class="min-w-0 rounded border border-border bg-background p-2"></label>
          <label class="grid gap-1">{{ $t('instructor.workspace.role') }}
            <select v-model="role" class="rounded border border-border bg-background p-2">
              <option value="teaching_assistant">{{ $t('instructor.workspace.teaching_assistant') }}</option>
              <option value="co_instructor">{{ $t('instructor.workspace.co_instructor') }}</option>
            </select>
          </label>
          <AppButton type="submit" :disabled="busy || !did.trim() || members.some(m => m.staff_did === did.trim())">{{ $t('instructor.workspace.appoint') }}</AppButton>
        </form>
      </section>
      <section v-for="group in [{ label: 'unassigned', rows: unassigned }, { label: 'escalations', rows: escalations }, { label: 'assigned', rows: assigned }]" :key="group.label" class="space-y-2">
        <h2 class="font-semibold">{{ $t('instructor.workspace.' + group.label) }} ({{ group.rows.length }})</h2>
        <article v-for="item in group.rows" :key="item.id" class="grid gap-2">
          <ReviewQueueLink :item="item" />
          <div v-if="course.capabilities.can_manage_staff && item.subtitle !== 'Decision conflict'" class="flex flex-wrap items-end gap-2">
            <label class="grid min-w-0 flex-1 gap-1 text-sm">{{ $t('instructor.workspace.assignTo') }}
              <select v-model="assignee[item.id]" class="w-full rounded-lg border border-border bg-card p-2">
                <option :value="undefined" disabled>{{ $t('instructor.workspace.chooseStaff') }}</option>
                <option v-for="id in reviewers.filter(r => r !== item.reviewer_did)" :key="id" :value="id">{{ id }}</option>
              </select>
            </label>
            <AppButton size="sm" variant="outline" :disabled="busy || !assignee[item.id]" @click="assign(item, assignee[item.id]!)">{{ $t(item.reviewer_did ? 'instructor.workspace.reassign' : 'instructor.workspace.assign') }}</AppButton>
            <AppButton v-if="isOwner && item.reviewer_did !== course.owner_did" size="sm" variant="outline" :disabled="busy" @click="assign(item, course.owner_did)">{{ $t('instructor.workspace.takeOver') }}</AppButton>
          </div>
        </article>
      </section>
    </template>
  </div>
</template>

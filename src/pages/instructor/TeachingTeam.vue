<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { useStaffNames } from '@/composables/useStaffNames'
import { AppButton } from '@/components/ui'
import PersonAvatar from '@/components/ui/PersonAvatar.vue'
import PersonSearch, { type FoundPerson } from '@/components/ui/PersonSearch.vue'
import ReviewQueueLink from '@/components/course/ReviewQueueLink.vue'
import CourseThumb from '@/components/course/CourseThumb.vue'
import type { Course, CourseStaffEntry, CourseStaffList, CourseStaffMembership, InboxItem } from '@/types'

const { invoke } = useLocalApi()
const { t } = useI18n()
const route = useRoute()
const staff = useStaffNames()
const localCourses = ref<Course[]>([])
const courseRow = computed(() => {
  const local = localCourses.value.find(row => row.id === courseId.value)
  return local ?? { id: courseId.value, title: course.value?.course_title ?? null }
})
const courses = ref<CourseStaffMembership[]>([])
const courseId = ref('')
const course = computed(() => courses.value.find(row => row.course_id === courseId.value))
const members = ref<CourseStaffEntry[]>([])
const items = ref<InboxItem[]>([])
const role = ref<'teaching_assistant' | 'co_instructor'>('teaching_assistant')
const error = ref('')
const busy = ref(false)
const ready = ref(false)
const assignee = ref<Record<string, string>>({})
const reviewers = computed(() => [...new Set([course.value?.owner_did ?? '', ...members.value.map(m => m.staff_did)])].filter(Boolean))
const unassigned = computed(() => items.value.filter(item => !item.reviewer_did))
const escalations = computed(() => items.value.filter(item => item.review_reason === 'escalated'))
const assigned = computed(() => items.value.filter(item => item.reviewer_did && item.review_reason !== 'escalated'))
const isOwner = computed(() => course.value?.capabilities.role === 'owner')
/** The owner first, then everyone the owner appointed. */
const team = computed<CourseStaffEntry[]>(() => course.value
  ? [
      members.value.find(m => m.role === 'owner') ?? { staff_did: course.value.owner_did, role: 'owner', can_release_grades: true, granted_at: '' },
      ...members.value.filter(m => m.role !== 'owner'),
    ]
  : [])
watch(team, list => { void staff.ensure(list.map(m => m.staff_did)) })
const roleLabel = (role: CourseStaffEntry['role']) => role === 'owner' ? t('instructor.workspace.owner') : t('instructor.workspace.' + role)

// The ⋯ menu for one staff member; closes on Escape or a press elsewhere.
const menuFor = ref<string | null>(null)
const copiedFor = ref<string | null>(null)
function closeMenu(event: Event) {
  if (event instanceof KeyboardEvent ? event.key === 'Escape' : !(event.target as Element | null)?.closest?.('[data-staff-menu]')) menuFor.value = null
}
onMounted(() => { document.addEventListener('pointerdown', closeMenu); document.addEventListener('keydown', closeMenu) })
onBeforeUnmount(() => { document.removeEventListener('pointerdown', closeMenu); document.removeEventListener('keydown', closeMenu) })
async function copyId(memberDid: string) {
  try {
    await navigator.clipboard.writeText(memberDid)
    copiedFor.value = memberDid
    setTimeout(() => { if (copiedFor.value === memberDid) copiedFor.value = null }, 2000)
  } catch (cause) { error.value = String(cause) }
}
function menuAction(run: () => Promise<void> | void) {
  menuFor.value = null
  void run()
}
function appoint(person: FoundPerson) {
  if (members.value.some(m => m.staff_did === person.did) || person.did === course.value?.owner_did) return
  void change(person.did, { role: role.value, canReleaseGrades: false })
}

onMounted(async () => {
  void invoke<Course[]>('list_courses', { status: null }).then(rows => { localCourses.value = rows }, () => {})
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
  menuFor.value = null
  assignee.value = {}
  error.value = ''
  ready.value = false
  try {
    const [list, queue] = await Promise.all([
      invoke<CourseStaffList | null>('course_staff_get_list', { courseId: id }),
      invoke<InboxItem[]>('instructor_inbox'),
    ])
    if (!current) return
    members.value = list?.payload.entries ?? []
    items.value = queue.filter(item => (item.course_id ?? item.review_course_id) === id)
    ready.value = true
  } catch (cause) { if (current) error.value = String(cause) }
})

async function change(staffDid: string, changeTo?: { role: CourseStaffEntry['role']; canReleaseGrades: boolean }) {
  busy.value = true
  error.value = ''
  try {
    const args = { courseId: courseId.value, staffDid }
    const list = changeTo
      ? await invoke<CourseStaffList>('course_staff_set_member', { ...args, ...changeTo })
      : await invoke<CourseStaffList>('course_staff_remove_member', args)
    members.value = list.payload.entries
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
  <div class="space-y-5">
    <h1 class="text-2xl font-bold">{{ $t('instructor.workspace.teachingTeam') }}</h1>
    <p v-if="error" role="alert" class="break-words text-error">{{ error }}</p>
    <div class="flex min-w-0 items-center gap-3 rounded-xl border border-border bg-card p-2.5">
      <CourseThumb v-if="courseId" :course="courseRow" class="w-24 sm:w-32" rounded="sm" />
      <label class="grid min-w-0 flex-1 gap-1 text-xs text-muted-foreground">{{ $t('instructor.workspace.course') }}
        <select v-model="courseId" :disabled="busy" class="w-full min-w-0 truncate rounded-lg border border-border bg-background p-2 text-sm font-semibold text-foreground">
          <option v-for="row in courses" :key="row.course_id" :value="row.course_id">{{ row.course_title }}</option>
        </select>
      </label>
    </div>
    <template v-if="course && ready">
      <div class="grid items-start gap-4 lg:grid-cols-2">
        <section v-if="isOwner" class="space-y-3 rounded-xl border border-border bg-card p-4" data-testid="team-add">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <h2 class="font-semibold">{{ $t('instructor.workspace.addToTeam') }}</h2>
            <div class="flex rounded-lg border border-border p-0.5 text-xs" role="radiogroup" :aria-label="$t('instructor.workspace.role')">
              <button
                v-for="r in (['teaching_assistant', 'co_instructor'] as const)"
                :key="r"
                type="button"
                role="radio"
                :aria-checked="role === r"
                class="min-h-8 rounded-md px-2.5 font-medium"
                :class="role === r ? 'bg-primary text-primary-foreground' : 'text-muted-foreground hover:text-foreground'"
                @click="role = r"
              >{{ $t('instructor.workspace.' + r) }}</button>
            </div>
          </div>
          <PersonSearch
            :label="$t('instructor.workspace.findPerson')"
            :action="$t('instructor.workspace.add')"
            :added="team.map(m => m.staff_did)"
            :busy="busy"
            @pick="appoint"
          />
        </section>

        <section class="rounded-xl border border-border bg-card p-4" data-testid="team-staff">
          <h2 class="mb-2 font-semibold">{{ $t('instructor.workspace.staffCount', { count: team.length }) }}</h2>
          <ul class="space-y-1">
            <li v-for="member in team" :key="member.staff_did" class="relative flex min-w-0 items-center gap-3 rounded-lg p-2" data-staff-menu>
              <PersonAvatar :name="staff.nameOf(member.staff_did)" :seed="member.staff_did" />
              <span class="min-w-0 flex-1">
                <strong class="block truncate text-sm leading-5">{{ staff.nameOf(member.staff_did) }}</strong>
                <span class="block truncate text-xs leading-5 text-muted-foreground">
                  <template v-if="staff.username(member.staff_did) && !staff.isSelf(member.staff_did)">@{{ staff.username(member.staff_did) }} · </template>{{ roleLabel(member.role) }}<template v-if="member.role === 'teaching_assistant' && member.can_release_grades"> · {{ $t('instructor.workspace.releasesGrades') }}</template>
                </span>
              </span>
              <span v-if="copiedFor === member.staff_did" class="text-xs text-muted-foreground" role="status">{{ $t('instructor.workspace.idCopied') }}</span>
              <button
                v-if="member.role !== 'owner'"
                type="button"
                class="grid h-9 w-9 flex-none place-items-center rounded-lg text-muted-foreground hover:bg-muted"
                :aria-label="$t('instructor.workspace.moreFor', { name: staff.nameOf(member.staff_did) })"
                aria-haspopup="menu"
                :aria-expanded="menuFor === member.staff_did"
                @click="menuFor = menuFor === member.staff_did ? null : member.staff_did"
              >
                <svg class="h-5 w-5" viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><circle cx="5" cy="12" r="1.8" /><circle cx="12" cy="12" r="1.8" /><circle cx="19" cy="12" r="1.8" /></svg>
              </button>
              <div v-if="menuFor === member.staff_did" role="menu" class="staff-menu">
                <template v-if="isOwner">
                  <button
                    v-if="member.role === 'teaching_assistant'"
                    type="button"
                    role="menuitemcheckbox"
                    :aria-checked="member.can_release_grades"
                    :disabled="busy"
                    @click="menuAction(() => change(member.staff_did, { role: member.role, canReleaseGrades: !member.can_release_grades }))"
                  >
                    <span class="flex-1">{{ $t('instructor.workspace.releaseAuthority') }}</span>
                    <span class="text-xs text-muted-foreground">{{ member.can_release_grades ? $t('instructor.workspace.on') : $t('instructor.workspace.off') }}</span>
                  </button>
                  <button
                    type="button"
                    role="menuitem"
                    :disabled="busy"
                    @click="menuAction(() => change(member.staff_did, { role: member.role === 'teaching_assistant' ? 'co_instructor' : 'teaching_assistant', canReleaseGrades: member.role === 'teaching_assistant' }))"
                  >{{ $t(member.role === 'teaching_assistant' ? 'instructor.workspace.makeCoInstructor' : 'instructor.workspace.makeAssistant') }}</button>
                </template>
                <button type="button" role="menuitem" @click="menuAction(() => copyId(member.staff_did))">
                  <span class="flex-1">{{ $t('instructor.workspace.copyId') }}</span>
                  <span class="text-xs text-muted-foreground">{{ $t('instructor.workspace.copyIdHint') }}</span>
                </button>
                <template v-if="isOwner">
                  <div class="my-1 border-t border-border" role="separator" />
                  <button type="button" role="menuitem" class="text-error hover:!bg-error/10" :disabled="busy" @click="menuAction(() => change(member.staff_did))">{{ $t('instructor.workspace.remove') }}</button>
                </template>
              </div>
            </li>
          </ul>
        </section>
      </div>

      <section v-for="group in [{ label: 'unassigned', rows: unassigned }, { label: 'escalations', rows: escalations }, { label: 'assigned', rows: assigned }]" :key="group.label" class="space-y-2">
        <h2 class="font-semibold">{{ $t('instructor.workspace.' + group.label) }} ({{ group.rows.length }})</h2>
        <p v-if="!group.rows.length" class="rounded-xl border border-dashed border-border px-4 py-3 text-sm text-muted-foreground">{{ $t('instructor.workspace.nothingHere') }}</p>
        <article v-for="item in group.rows" :key="item.id" class="grid gap-2 lg:grid-cols-[minmax(0,1fr)_minmax(0,24rem)] lg:items-center">
          <ReviewQueueLink :item="item" :course="courseRow" />
          <div v-if="course.capabilities.can_manage_staff && item.subtitle !== 'Decision conflict'" class="flex flex-wrap items-center gap-2">
            <select v-model="assignee[item.id]" :aria-label="$t('instructor.workspace.assignTo')" class="min-h-9 min-w-0 flex-1 basis-40 rounded-lg border border-border bg-card p-2 text-sm">
              <option :value="undefined" disabled>{{ $t('instructor.workspace.chooseStaff') }}</option>
              <option v-for="id in reviewers.filter(r => r !== item.reviewer_did)" :key="id" :value="id">{{ staff.nameOf(id) }}</option>
            </select>
            <AppButton size="sm" variant="outline" :disabled="busy || !assignee[item.id]" @click="assign(item, assignee[item.id]!)">{{ $t(item.reviewer_did ? 'instructor.workspace.reassign' : 'instructor.workspace.assign') }}</AppButton>
            <AppButton v-if="isOwner && item.reviewer_did !== course.owner_did" size="sm" variant="outline" :disabled="busy" @click="assign(item, course.owner_did)">{{ $t('instructor.workspace.takeOver') }}</AppButton>
          </div>
        </article>
      </section>
    </template>
  </div>
</template>

<style scoped>
.staff-menu {
  position: absolute;
  inset-inline-end: .5rem;
  top: calc(100% - .25rem);
  z-index: 20;
  width: min(16rem, calc(100vw - 3rem));
  padding: .375rem;
  border: 1px solid var(--app-border);
  border-radius: var(--radius-lg);
  background: var(--app-card);
  box-shadow: 0 12px 32px -8px rgb(0 0 0 / .28);
  font-size: .875rem;
}
.staff-menu button {
  display: flex;
  width: 100%;
  min-height: 2.5rem;
  align-items: center;
  gap: .5rem;
  padding: .5rem .75rem;
  border-radius: var(--radius);
  text-align: start;
}
.staff-menu button:hover:not(:disabled) { background: var(--app-muted); }
.staff-menu button:disabled { opacity: .5; }
</style>

<script setup lang="ts">
// Unified course & tutorial composer.
//
// One surface for both kinds: outline on the left (chapters hidden for
// tutorials — one implicit chapter), the selected element's editor on
// the right. Draft ↔ publish lifecycle wraps the existing
// `publish_course` pipeline.
import { computed, ref, toRaw, watch } from 'vue'
import { onBeforeRouteLeave, onBeforeRouteUpdate, useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { AppButton, AppInput, AppModal, AppTabs, AppTextarea, ConfirmDialog, EmptyState, StatusBadge } from '@/components/ui'
import CoverPicker from '@/components/composer/CoverPicker.vue'
import OutlinePanel from '@/components/composer/OutlinePanel.vue'
import NewCourseStart, { type NewCourseStart as StartFrom } from '@/components/composer/NewCourseStart.vue'
import ElementEditorHost from '@/components/composer/ElementEditorHost.vue'
import LicencePicker from '@/components/composer/LicencePicker.vue'
import MatchesPanel from '@/components/composer/MatchesPanel.vue'
import StudioRunPanel from '@/components/composer/StudioRunPanel.vue'
import StudioDraftPanel from '@/components/composer/drafts/StudioDraftPanel.vue'
import StudioDraftSetup from '@/components/composer/drafts/StudioDraftSetup.vue'
import VideoStudio from '@/components/composer/video/VideoStudio.vue'
import { useStudio } from '@/composables/useStudio'
import { useCourseCover } from '@/composables/useCourseCover'
import { useSettleIn } from '@/composables/useMotion'
import type { DraftKind, CourseStudio, LessonFeedback, StudioDocument, StudioRun, TutorPolicy } from '@/types'
import type {
  Chapter,
  Course,
  CourseCompletionPolicy,
  CreateCourseRequest,
  Element,
  ElementSkillTag,
  PreviewReceipt,
  PublishCourseResult,
  UpdateCourseRequest,
} from '@/types'
import { parseDownloadError } from '@/utils/pluginDownload'
import { IRL_REVIEW_PLUGIN_ID } from '@/utils/irlReviewConfig'
import { defaultCoverOptions, generateCourseCover, type CourseCoverOptions } from '@/utils/courseCover'
import { sanitizeSvg } from '@/utils/sanitize'
import { parseOutline } from '@/utils/courseOutline'
import { packageErrorMessage } from '@/components/composer/packageMessages'

const { invoke } = useLocalApi()
const route = useRoute()
const router = useRouter()
const { t } = useI18n()
const studio = useStudio()
const stage = ref('curriculum')
const courseStudio = ref<StudioDocument<CourseStudio> | null>(null)
const studioBaseline = ref('')
const studioDirty = computed(() => courseStudio.value !== null && JSON.stringify(courseStudio.value) !== studioBaseline.value)
const savingStudio = ref(false)
const editorDirty = ref(false)
const editorRevision = ref(0)
const discardEditor = ref(false)
let editorDecision: ((leave: boolean) => void) | null = null
function confirmEditorLeave(): Promise<boolean> {
  if (!editorDirty.value) return Promise.resolve(true)
  if (editorDecision) return Promise.resolve(false)
  discardEditor.value = true
  return new Promise(resolve => { editorDecision = resolve })
}
function resolveEditorLeave(leave: boolean) { discardEditor.value = false; if (leave) { editorDirty.value = false; editorRevision.value++ }; editorDecision?.(leave); editorDecision = null }
async function selectElement(element: Element) { if (await confirmEditorLeave()) selectedElement.value = element }

const selectedWorkflow = ref('')
const initialPrompt = ref('')
const showRunSetup = ref(false)
const activeRun = ref<string | null>(null)
const preparingRun = ref(false)
const lessonFeedback = ref<LessonFeedback[]>([])
// The author's drafts for this course (runs with `draft` set). The panel
// shows the selected lesson's open draft; unreviewed ones hold publishing.
const drafts = ref<StudioDocument<StudioRun>[]>([])
const showDraftSetup = ref(false)
const draftKind = ref<DraftKind>()
const hasLessonImages = computed(() => /<img\b|!\[/i.test(selectedElement.value?.content_inline ?? ''))
const draftClosed = ref<string | null>(null)
// A kept or undone draft stays open only right after the author acted on it.
const recentDraft = ref<string | null>(null)
const openDraft = computed(() => drafts.value.find(item => item.value.element_id === selectedElement.value?.id
  && item.id !== draftClosed.value
  && (['prepared', 'failed', 'review'].includes(item.value.status) || item.id === recentDraft.value)) ?? null)
const unreviewedDrafts = computed(() => drafts.value.filter(item => item.value.status === 'review' && item.value.draft?.kind !== 'activity_plan'))
const draftSupported = computed(() =>
  selectedElement.value?.element_type === 'text' || selectedElement.value?.element_type === 'quiz',
)
async function reloadDrafts() {
  if (!course.value) return
  drafts.value = await invoke<StudioDocument<StudioRun>[]>('studio_list_drafts', { courseId: course.value.id }).catch(() => drafts.value)
}
const videoOpen = ref(false)
function openVideo() {
  if (editorDirty.value) { error.value = t('instructor.studio.saveLessonFirst'); return }
  showDraftSetup.value = false; showRunSetup.value = false
  videoOpen.value = true
}
async function closeVideo() { if (await confirmEditorLeave()) { videoOpen.value = false; editorDirty.value = false } }
async function videoKept(elementId: string) {
  videoOpen.value = false
  await reloadAfterRun()
  selectedElement.value = Object.values(elements.value).flat().find(element => element.id === elementId) ?? selectedElement.value
}
function openDraftSetup(kind?: DraftKind) {
  if (editorDirty.value) { error.value = t('instructor.studio.saveLessonFirst'); return }
  showRunSetup.value = false
  draftKind.value = kind
  showDraftSetup.value = true
}
function draftChanged(id: string, next: StudioDocument<StudioRun> | null) {
  drafts.value = next ? [next, ...drafts.value.filter(item => item.id !== next.id)] : drafts.value.filter(item => item.id !== id)
  if (next) { draftClosed.value = null; recentDraft.value = next.id }
}
function drafted(next: StudioDocument<StudioRun>) { showDraftSetup.value = false; draftChanged(next.id, next) }
const stages = computed(() => [
  { id: 'brief', label: t('instructor.studio.brief'), done: Boolean(courseStudio.value?.value.outcome.trim()), status: courseStudio.value?.value.outcome.trim() ? t('instructor.studio.saved') : t('instructor.studio.notStarted') },
  { id: 'sources', label: t('instructor.studio.sources'), done: Boolean(courseStudio.value?.value.sources.some(source => source.selected)), status: t('instructor.studio.sourceCount', { count: courseStudio.value?.value.sources.filter(source => source.selected).length ?? 0 }) },
  { id: 'curriculum', label: t('instructor.studio.curriculum'), done: false, status: t('instructor.studio.elementCount', { count: totalElements.value }) },
  { id: 'review', label: t('instructor.studio.review'), done: course.value?.status === 'published', status: t(course.value?.status === 'published' ? 'instructor.studio.published' : 'instructor.studio.awaitingReview') },
])
const stageIndex = computed(() => stages.value.findIndex(item => item.id === stage.value))
// The next stage settles in where the last one stood; saving and the switch
// itself never wait for it.
const stageContent = ref<HTMLElement | null>(null)
const settleStage = useSettleIn()
watch(stage, () => settleStage(stageContent.value), { flush: 'post' })
async function saveStudio() {
  if (!courseStudio.value || !studioDirty.value) return true
  savingStudio.value = true; error.value = ''
  try {
    courseStudio.value = await invoke<StudioDocument<CourseStudio>>('studio_save_course', { document: courseStudio.value })
    studioBaseline.value = JSON.stringify(courseStudio.value)
    return true
  } catch (e) { error.value = String(e); return false } finally { savingStudio.value = false }
}
async function switchStage(next: string) { if (next === stage.value) return; if (!await confirmEditorLeave()) return; if (await saveStudio()) { stage.value = next; showRunSetup.value = false } }
async function saveBeforeLeaving() {
  return await confirmEditorLeave() && (!studioDirty.value || await saveStudio())
}
onBeforeRouteLeave(saveBeforeLeaving)
onBeforeRouteUpdate((to, from) => to.params.id === from.params.id || saveBeforeLeaving())
function addSource() { courseStudio.value?.value.sources.push({ id: crypto.randomUUID(), title: '', text: '', selected: true }) }
async function openRunSetup() {
  if (editorDirty.value) { error.value = t('instructor.studio.saveLessonFirst'); return }
  try { await studio.refresh(); showDraftSetup.value = false; showRunSetup.value = true; selectedWorkflow.value ||= studio.workflows.value[0]?.id ?? '' } catch (e) { error.value = String(e) }
}
async function prepareRun() {
  if (!course.value || !selectedElement.value || !await saveStudio()) return
  preparingRun.value = true; error.value = ''
  try {
    const run = await invoke<StudioDocument<StudioRun>>('studio_prepare_run', { courseId: course.value.id, elementId: selectedElement.value.id, workflowId: selectedWorkflow.value, initialPrompt: initialPrompt.value })
    activeRun.value = run.id; showRunSetup.value = false
  } catch (e) { error.value = String(e) } finally { preparingRun.value = false }
}

async function improveFromFeedback(item: LessonFeedback) {
  const element = Object.values(elements.value).flat().find(value => value.id === item.element_id)
  if (!element) return
  selectedElement.value = element
  initialPrompt.value = t('instructor.studio.improvePrompt')
  await switchStage('curriculum')
  await openRunSetup()
}


const isNew = computed(() => route.params.id === undefined)
const kind = computed<'course' | 'tutorial'>(() => {
  if (course.value) return course.value.kind === 'tutorial' ? 'tutorial' : 'course'
  return route.query.kind === 'tutorial' ? 'tutorial' : 'course'
})

const course = ref<Course | null>(null)
const chapters = ref<Chapter[]>([])
const elements = ref<Record<string, Element[]>>({})
const selectedElement = ref<Element | null>(null)
const workflowSupported = computed(() => Boolean(selectedElement.value && [
  'text', 'quiz', 'assessment', 'objective_single_mcq', 'objective_multi_mcq',
  'subjective_mcq', 'essay',
].includes(selectedElement.value.element_type)))
const loading = ref(false)
const error = ref('')

interface AttestorDraft {
  did: string
  publicKeyHex: string
}

const policyEnabled = ref(false)
const policyThreshold = ref('1')
const policyAttestors = ref<AttestorDraft[]>([])
const policyRequireLeaves = ref(false)
const policySaving = ref(false)
const policyMessage = ref('')
const policyError = ref('')
const savedPolicySnapshot = ref('')

function policySnapshot(): string {
  return JSON.stringify({
    enabled: policyEnabled.value,
    threshold: policyThreshold.value,
    attestors: policyAttestors.value,
    leaves: policyRequireLeaves.value,
  })
}

const policyDirty = computed(() => policySnapshot() !== savedPolicySnapshot.value)

function setPolicyForm(policy: CourseCompletionPolicy | null) {
  policyEnabled.value = policy !== null
  policyThreshold.value = String(policy?.required_attestors ?? 1)
  policyAttestors.value = (policy?.authorized_attestors ?? []).map(attestor => ({
    did: attestor.did,
    publicKeyHex: attestor.public_key_hex,
  }))
  policyRequireLeaves.value = policy?.evidence_requirements.some(
    requirement => requirement.kind === 'completion-leaf' && requirement.format_version === 1,
  ) ?? false
  savedPolicySnapshot.value = policySnapshot()
}

async function loadPolicy(courseId: string) {
  const policy = await invoke<CourseCompletionPolicy | null>('get_course_completion_policy', { courseId })
  setPolicyForm(policy)
}

function addPolicyAttestor() {
  policyAttestors.value.push({ did: '', publicKeyHex: '' })
}

function removePolicyAttestor(index: number) {
  policyAttestors.value.splice(index, 1)
}

function buildPolicy(): CourseCompletionPolicy {
  const authorized_attestors = policyAttestors.value
    .map(attestor => ({
      did: attestor.did.trim(),
      public_key_hex: attestor.publicKeyHex.trim(),
    }))
    .sort((left, right) => left.did < right.did ? -1 : left.did > right.did ? 1 : 0)
  const required_attestors = Number(policyThreshold.value)
  if (!Number.isInteger(required_attestors) || required_attestors < 1 || required_attestors > authorized_attestors.length) {
    throw new Error(t('instructor.compose.policyThresholdError'))
  }
  if (authorized_attestors.some(attestor => !attestor.did || !attestor.public_key_hex)) {
    throw new Error(t('instructor.compose.policyAttestorError'))
  }
  const evidence_requirements = [
    ...(policyRequireLeaves.value ? [{ kind: 'completion-leaf', format_version: 1 }] : []),
    { kind: 'completion-root', format_version: 1 },
  ]
  return {
    format_version: 1,
    required_attestors,
    authorized_attestors,
    evidence_requirements,
  }
}

async function savePolicy() {
  if (!course.value) return
  policySaving.value = true
  policyError.value = ''
  policyMessage.value = ''
  try {
    const policy = policyEnabled.value ? buildPolicy() : null
    await invoke('set_course_completion_policy', { courseId: course.value.id, policy })
    setPolicyForm(policy)
    policyMessage.value = policy
      ? t('instructor.compose.policySaved')
      : t('instructor.compose.policyCleared')
  } catch (e) {
    policyError.value = String(e)
  } finally {
    policySaving.value = false
  }
}

// ── New draft form ──────────────────────────────────────────────
const newTitle = ref('')
const newDescription = ref('')
const newTagsCsv = ref('')
const creating = ref(false)
// New drafts start with a drawn cover; the creator can change or remove it.
const newCover = ref<CourseCoverOptions | null>(defaultCoverOptions(route.query.kind === 'tutorial' ? 'tutorial' : 'course'))

async function createDraft(start: StartFrom = { type: 'blank' }) {
  if (!newTitle.value.trim()) {
    error.value = t('instructor.compose.needTitle')
    return
  }
  creating.value = true
  error.value = ''
  let created: Course | null = null
  try {
    const req: CreateCourseRequest = {
      title: newTitle.value.trim(),
      description: newDescription.value.trim() || null,
      tags: newTagsCsv.value.split(',').map(t => t.trim()).filter(Boolean),
      kind: kind.value,
      thumbnail_svg: newCover.value ? generateCourseCover(newCover.value) : null,
    }
    created = await invoke<Course>('create_course', { req })
    await fillDraft(created.id, start)
    await router.replace(`/instructor/composer/${created.id}`)
  } catch (e) {
    error.value = start.type === 'package' ? t(packageErrorMessage(e).key, packageErrorMessage(e).params) : String(e)
    // A draft made before the starting point failed still opens, so nothing is lost.
    if (created) await router.replace(`/instructor/composer/${created.id}`)
  } finally {
    creating.value = false
  }
}

/** Fills a new draft from where the author chose to start. */
async function fillDraft(courseId: string, start: StartFrom) {
  const addChapter = (title: string) => invoke<Chapter>('create_chapter', { courseId, req: { title } })
  switch (start.type) {
    case 'outline':
      for (const chapter of parseOutline(start.text)) {
        const made = await addChapter(chapter.title || t('instructor.newCourse.untitledChapter'))
        for (const lesson of chapter.lessons) {
          await invoke<Element>('create_element', { chapterId: made.id, req: { title: lesson, element_type: 'text' } })
        }
      }
      return
    case 'package': {
      const chapter = await addChapter(kind.value === 'tutorial' ? 'Content' : start.pkg.title)
      await invoke<Element>('create_element', {
        chapterId: chapter.id,
        req: { title: start.pkg.title, element_type: 'package', content_hash: start.pkg.hash },
      })
      return
    }
    case 'tutorial':
      await invoke<Chapter>('copy_course_into_chapter', { sourceCourseId: start.tutorialId, targetCourseId: courseId })
      return
    default:
      // Tutorials get their single implicit chapter up front.
      if (kind.value === 'tutorial') await addChapter('Content')
  }
}

// ── Load ────────────────────────────────────────────────────────
async function load(courseId: string) {
  loading.value = true
  error.value = ''
  try {
    course.value = await invoke<Course>('get_course', { courseId })
    if (!course.value) throw new Error(t('instructor.compose.notFoundTitle'))
    courseStudio.value = await invoke<StudioDocument<CourseStudio>>('studio_get_course', { courseId })
    studioBaseline.value = JSON.stringify(courseStudio.value)
    await Promise.all([reloadOutline(), loadPolicy(courseId), reloadDrafts()])
    lessonFeedback.value = await invoke<LessonFeedback[]>('studio_list_lesson_feedback', { courseId, elementId: null }).catch(() => [])
  } catch (e) {
    error.value = String(e)
    course.value = null
  } finally {
    loading.value = false
  }
}

async function reloadAfterRun() {
  await reloadOutline()
  editorRevision.value++
  editorDirty.value = false
}

async function reloadOutline() {
  if (!course.value) return
  chapters.value = await invoke<Chapter[]>('list_chapters', { courseId: course.value.id })
  const map: Record<string, Element[]> = {}
  for (const ch of chapters.value) {
    map[ch.id] = await invoke<Element[]>('list_elements', { chapterId: ch.id })
  }
  elements.value = map
  if (!selectedElement.value) selectedElement.value = Object.values(map).flat()[0] ?? null
  // Keep the selection fresh (it may have moved or been deleted).
  if (selectedElement.value) {
    const found = Object.values(map).flat().find(e => e.id === selectedElement.value?.id)
    selectedElement.value = found ?? null
  }
}

watch(() => selectedElement.value?.id, () => { showDraftSetup.value = false; videoOpen.value = false })
watch(() => route.params.id, (id) => {
  selectedElement.value = null
  activeRun.value = null
  drafts.value = []
  showDraftSetup.value = false
  editorDirty.value = false
  if (typeof id === 'string') void load(id)
}, { immediate: true })

// ── Course metadata editing ─────────────────────────────────────
const editingMeta = ref(false)
const metaTab = ref('details')
const metaTutor = ref<TutorPolicy>({ enabled: false, guidance: 'socratic', initial_prompt: '' })
const metaTitle = ref('')
const metaDescription = ref('')
const savingMeta = ref(false)

function openMetaEditor() {
  if (!course.value) return
  metaTitle.value = course.value.title
  metaDescription.value = course.value.description ?? ''
  if (courseStudio.value) metaTutor.value = structuredClone(toRaw(courseStudio.value.value.tutor))
  metaTab.value = 'details'
  editingMeta.value = true
}

function closeMetaEditor() {
  editingMeta.value = false
}

async function saveMeta() {
  if (!course.value || !metaTitle.value.trim()) return
  savingMeta.value = true
  try {
    const req: UpdateCourseRequest = {
      title: metaTitle.value.trim(),
      description: metaDescription.value.trim() || null,
    }
    course.value = await invoke<Course>('update_course', { courseId: course.value.id, req })
    if (courseStudio.value) courseStudio.value.value.tutor = structuredClone(toRaw(metaTutor.value))
    if (await saveStudio()) editingMeta.value = false
  } catch (e) {
    error.value = String(e)
  } finally {
    savingMeta.value = false
  }
}

// ── Cover ───────────────────────────────────────────────────────
// A drawn cover is stored as the course's `thumbnail_svg`. An image cover
// (`thumbnail_cid`) takes precedence, so the picker is not offered over one.
const { fieldSlot } = useCourseCover()
const coverOpen = ref(false)
const coverOpening = ref(false)
const coverInitial = ref<CourseCoverOptions>(defaultCoverOptions('course'))
const coverRevision = ref(0)
const savingCover = ref(false)
const coverError = ref('')
const courseCoverSvg = computed(() => course.value?.thumbnail_svg ? sanitizeSvg(course.value.thumbnail_svg) : '')
const hasImageCover = computed(() => Boolean(course.value?.thumbnail_cid?.trim()))

async function courseSkillIds(current: Course): Promise<string[]> {
  const ids = new Set(current.skill_ids ?? [])
  const tags = await Promise.all(Object.values(elements.value).flat().map(element =>
    invoke<ElementSkillTag[]>('list_element_skill_tags', { elementId: element.id }).catch(() => [])))
  for (const tag of tags.flat()) ids.add(tag.skill_id)
  return [...ids]
}

async function openCover() {
  coverError.value = ''
  if (!course.value) {
    coverInitial.value = newCover.value ?? defaultCoverOptions(kind.value)
  } else {
    coverOpening.value = true
    try {
      const slot = await fieldSlot(await courseSkillIds(course.value)).catch(() => null)
      coverInitial.value = defaultCoverOptions(course.value.id, slot)
    } finally {
      coverOpening.value = false
    }
  }
  coverRevision.value++
  coverOpen.value = true
}

async function saveCover(svg: string) {
  if (!course.value) return
  savingCover.value = true
  coverError.value = ''
  try {
    const req: UpdateCourseRequest = { thumbnail_svg: svg }
    course.value = await invoke<Course>('update_course', { courseId: course.value.id, req })
    coverOpen.value = false
  } catch (e) {
    coverError.value = String(e)
  } finally {
    savingCover.value = false
  }
}

function applyCover(options: CourseCoverOptions) {
  if (!course.value) { newCover.value = options; coverOpen.value = false; return }
  void saveCover(generateCourseCover(options))
}

function removeCover() {
  if (!course.value) { newCover.value = null; coverOpen.value = false; return }
  void saveCover('')
}

// ── Element selection + mutation fan-in ─────────────────────────
function onElementUpdated(el: Element) {
  if (selectedElement.value?.id === el.id) selectedElement.value = el
  const list = elements.value[el.chapter_id]
  if (list) {
    const idx = list.findIndex(e => e.id === el.id)
    if (idx >= 0) list[idx] = el
  }
}

function onElementDeleted(id: string) {
  if (selectedElement.value?.id === id) selectedElement.value = null
  void reloadOutline()
}

// ── Publish / delete ────────────────────────────────────────────
const showPublishConfirm = ref(false)
const lessonsInOrder = computed(() => chapters.value.flatMap(ch => elements.value[ch.id] ?? []))
const matchesPanel = ref<InstanceType<typeof MatchesPanel> | null>(null)
const publishMessage = computed(() => {
  const open = matchesPanel.value?.open.length ?? 0
  return [t('instructor.compose.confirmPublishMessage', { title: course.value?.title ?? '' }),
    open && t('credits.matches.confirm', { count: open }, open)].filter(Boolean).join(' ')
})
/** Compares once more; the answer joins the question when it arrives. */
function confirmPublish() {
  showPublishConfirm.value = true
  void matchesPanel.value?.check()
}
async function editLesson(lesson: Element) {
  selectedElement.value = lesson
  await switchStage('curriculum')
}
const releaseReviewed = ref(false)
watch([courseStudio, elements, course], () => { releaseReviewed.value = false }, { deep: true })
const publishing = ref(false)
const publishResult = ref<PublishCourseResult | null>(null)
const showDeleteConfirm = ref(false)
const deleting = ref(false)

const totalElements = computed(() =>
  Object.values(elements.value).reduce((n, list) => n + list.length, 0),
)

const unverifiedIrlTitles = ref<string[]>([])

let previewCheckRevision = 0
async function refreshIrlPreviewBlockers() {
  const revision = ++previewCheckRevision
  const irlElements = Object.values(elements.value)
    .flat()
    .filter(e => e.element_type === 'plugin' && e.plugin_id === IRL_REVIEW_PLUGIN_ID)
  if (!irlElements.length) {
    unverifiedIrlTitles.value = []
    return
  }
  unverifiedIrlTitles.value = irlElements.map(el => el.title)
  const missing: string[] = []
  for (const el of irlElements) {
    if (!el.plugin_config_cid) {
      missing.push(el.title)
      continue
    }
    try {
      const configJson = await invoke<string>('content_get_text', { hash: el.plugin_config_cid })
      const receipt = await invoke<PreviewReceipt>('irl_get_preview_receipt', {
        elementId: el.id,
        configJson,
      })
      if (!receipt.verified) missing.push(el.title)
    } catch {
      missing.push(el.title)
    }
  }
  if (revision === previewCheckRevision) unverifiedIrlTitles.value = missing
}

watch(elements, () => {
  void refreshIrlPreviewBlockers()
}, { deep: true })

const publishBlockers = computed<string[]>(() => {
  const blockers: string[] = []
  if (editorDirty.value) blockers.push(t('instructor.studio.saveLessonFirst'))
  if (!totalElements.value) blockers.push(t('instructor.compose.blockerNeedElement'))
  if (course.value && !course.value.licence) blockers.push(t('credits.blockerLicence'))
  const unbound = Object.values(elements.value)
    .flat()
    .filter(e => e.element_type === 'plugin' && !e.plugin_id)
  if (unbound.length) {
    blockers.push(t('instructor.compose.blockerUnboundPlugins', { count: unbound.length }, unbound.length))
  }
  const unattached = Object.values(elements.value)
    .flat()
    .filter(e => e.element_type === 'package' && !e.content_cid)
  if (unattached.length) {
    blockers.push(t('instructor.compose.blockerUnattachedPackages', { count: unattached.length }, unattached.length))
  }
  if (unverifiedIrlTitles.value.length) {
    blockers.push(t('instructor.compose.blockerIrlPreviewRequired', { lessons: unverifiedIrlTitles.value.join(', ') }))
  }
  if (policyDirty.value) blockers.push(t('instructor.compose.blockerPolicyUnsaved'))
  if (unreviewedDrafts.value.length) {
    const titles = new Set(unreviewedDrafts.value.map(item => Object.values(elements.value).flat().find(e => e.id === item.value.element_id)?.title ?? ''))
    blockers.push(t('instructor.studio.drafts.blocker', { lessons: [...titles].filter(Boolean).join(', ') }))
  }
  return blockers
})

async function publish() {
  if (!course.value) return
  publishing.value = true
  error.value = ''
  try {
    publishResult.value = await invoke<PublishCourseResult>('publish_course', {
      courseId: course.value.id,
    })
    course.value = await invoke<Course>('get_course', { courseId: course.value.id })
  } catch (e) {
    error.value = parseDownloadError(e) ? t('instructor.compose.publishNeedsVideos') : String(e)
  } finally {
    publishing.value = false
    showPublishConfirm.value = false
  }
}

async function deleteCourse() {
  if (!course.value) return
  deleting.value = true
  try {
    await invoke('delete_course', { courseId: course.value.id })
    router.replace('/instructor')
  } catch (e) {
    error.value = String(e)
  } finally {
    deleting.value = false
    showDeleteConfirm.value = false
  }
}
</script>

<template>
  <!-- ── New draft ─────────────────────────────────────────────── -->
  <NewCourseStart
    v-if="isNew && !course"
    v-model:cover="newCover"
    v-model:title="newTitle"
    v-model:description="newDescription"
    v-model:tags="newTagsCsv"
    :kind="kind"
    :creating="creating"
    :error="error"
    @create="createDraft"
    @cancel="router.back()"
    @more-covers="openCover"
    @kind="k => router.replace({ query: { ...route.query, kind: k } })"
  />

  <!-- ── Loading ───────────────────────────────────────────────── -->
  <div v-else-if="loading" class="space-y-4">
    <div class="h-8 w-72 animate-pulse rounded bg-muted-foreground/15" />
    <div class="grid grid-cols-[280px_1fr] gap-4">
      <div class="h-96 animate-pulse rounded-xl bg-muted-foreground/8" />
      <div class="h-96 animate-pulse rounded-xl bg-muted-foreground/8" />
    </div>
  </div>

  <!-- ── Composer ──────────────────────────────────────────────── -->
  <div v-else-if="course" class="space-y-5 min-w-0">
    <!-- Header -->
    <div class="flex flex-wrap items-start justify-between gap-4">
      <div class="flex min-w-0 max-w-full items-start gap-4">
      <button
        type="button"
        class="composer-cover composer-cover--button pressable shrink-0"
        :class="{ 'composer-cover--empty': !courseCoverSvg }"
        :aria-label="courseCoverSvg ? t('instructor.cover.change') : t('instructor.cover.add')"
        :aria-busy="coverOpening || undefined"
        :disabled="coverOpening"
        data-cover-open
        @click="openCover"
      >
        <span v-if="courseCoverSvg" class="composer-cover__art" v-html="courseCoverSvg" />
        <span v-else>{{ t('instructor.cover.add') }}</span>
      </button>
      <div class="min-w-0 flex-1">
        <div class="flex items-center gap-2 mb-1.5">
          <StatusBadge :status="course.status" />
          <span class="rounded-full bg-muted px-2 py-0.5 text-[10px] font-medium uppercase tracking-wide text-muted-foreground">
            {{ kind }}
          </span>
          <span class="text-xs text-muted-foreground">v{{ course.version }}</span>
        </div>
        <button
          class="group flex max-w-full items-center gap-2 text-start"
          :title="$t('instructor.compose.editMeta')"
          @click="openMetaEditor"
        >
          <h1 class="text-2xl font-bold text-foreground truncate">{{ course.title }}</h1>
          <svg class="h-4 w-4 shrink-0 text-muted-foreground opacity-0 transition-opacity group-hover:opacity-100" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
            <path stroke-linecap="round" stroke-linejoin="round" d="M11 5H6a2 2 0 00-2 2v11a2 2 0 002 2h11a2 2 0 002-2v-5m-1.414-9.414a2 2 0 112.828 2.828L11.828 15H9v-2.828l8.586-8.586z" />
          </svg>
        </button>
        <p v-if="course.description" class="mt-1 text-sm text-muted-foreground line-clamp-2">
          {{ course.description }}
        </p>
      </div>
      </div>
      <div class="flex flex-wrap gap-2">
        <AppButton type="button"
          v-if="course.status === 'draft'"
          :loading="publishing"
          :disabled="savingStudio"
          :title="publishBlockers.join(' ')"
          @click="switchStage('review')"
        >
          {{ t('instructor.studio.reviewPublish') }}
        </AppButton>
        <AppButton type="button" variant="secondary" size="sm" @click="router.push(`/instructor/courses/${course.id}/learners`)">{{ t('instructor.studio.insights') }}</AppButton>
        <AppButton type="button" variant="ghost" size="sm" @click="openMetaEditor">{{ t('instructor.studio.settings') }}</AppButton>
      </div>
    </div>

    <section class="overflow-hidden rounded-xl border border-border bg-card" :aria-label="t('instructor.studio.courseCreator')">
      <nav :aria-label="t('instructor.studio.creationStages')" class="border-b border-border">
        <ol class="grid grid-cols-4 divide-x divide-border">
          <li v-for="(item, index) in stages" :key="item.id" class="min-w-0">
            <button type="button" class="pressable selection-indicator flex min-h-20 w-full flex-col items-center justify-center gap-2 px-1 py-3 text-center sm:flex-row sm:justify-start sm:px-4 sm:text-start [--press-scale:0.985] [--selection-background:color-mix(in_srgb,var(--app-primary)_10%,transparent)] [--selection-shadow:inset_0_-3px_0_var(--app-primary)]" :class="stage === item.id ? 'text-primary' : 'hover:bg-muted/40 text-muted-foreground'" :aria-current="stage === item.id ? 'step' : undefined" aria-controls="course-stage-content" :disabled="savingStudio" @click="switchStage(item.id)">
              <span class="flex h-7 w-7 shrink-0 items-center justify-center rounded-full text-xs font-semibold" :class="stage === item.id ? 'bg-primary text-primary-foreground' : item.done ? 'bg-success/10 text-success-text' : 'border border-border'">{{ item.done ? '✓' : index + 1 }}</span>
              <span class="min-w-0"><strong class="block text-[11px] sm:text-sm">{{ item.label }}</strong><small class="mt-1 hidden text-xs font-normal text-muted-foreground sm:block">{{ item.status }}</small></span>
            </button>
          </li>
        </ol>
      </nav>
      <div id="course-stage-content" ref="stageContent" role="region" :aria-label="stages[stageIndex]?.label" class="space-y-5 p-4 sm:p-6">
      <form v-if="stage === 'brief' && courseStudio" class="max-w-3xl space-y-5" @submit.prevent="saveStudio">
        <header><h2 class="text-xl font-semibold">{{ t('instructor.studio.briefHeading') }}</h2><p class="mt-2 text-sm text-muted-foreground">{{ t('instructor.studio.briefHelp') }}</p></header>
        <AppInput v-model="courseStudio.value.audience" :label="t('instructor.studio.audience')" :maxlength="4000" />
        <AppInput v-model="courseStudio.value.prerequisites" :label="t('instructor.studio.prerequisites')" :maxlength="4000" />
        <AppTextarea v-model="courseStudio.value.outcome" :label="t('instructor.studio.outcome')" :rows="3" :maxlength="8000" />
        <AppTextarea v-model="courseStudio.value.initial_prompt" :label="t('instructor.studio.coursePrompt')" :rows="5" :maxlength="16000" />
        <p class="text-xs text-muted-foreground">{{ t('instructor.studio.coursePromptHelp') }}</p>
        <AppButton type="submit" :loading="savingStudio" :disabled="!studioDirty">{{ t('common.actions.save') }}</AppButton>
      </form>
      <section v-if="stage === 'sources' && courseStudio" class="space-y-5">
        <header class="flex flex-wrap items-center justify-between gap-3"><div><h2 class="text-xl font-semibold">{{ t('instructor.studio.sources') }}</h2><p class="mt-2 text-sm text-muted-foreground">{{ t('instructor.studio.sourceHelp') }}</p></div><AppButton type="button" :disabled="courseStudio.value.sources.length >= 30" @click="addSource">{{ t('instructor.studio.addSource') }}</AppButton></header>
        <div v-for="(source, index) in courseStudio.value.sources" :key="source.id" class="rounded-lg border border-border p-4 space-y-4">
          <div class="flex items-center justify-between gap-3"><label class="flex items-center gap-2 text-sm"><input v-model="source.selected" type="checkbox">{{ t('instructor.studio.includeSource') }}</label><AppButton type="button" variant="ghost" size="sm" @click="courseStudio.value.sources.splice(index, 1)">{{ t('common.actions.delete') }}</AppButton></div>
          <AppInput v-model="source.title" :label="t('instructor.studio.sourceTitle')" :maxlength="200" />
          <AppTextarea v-model="source.text" :label="t('instructor.studio.sourceText')" :rows="5" :maxlength="32000" />
        </div>
        <AppButton type="button" :loading="savingStudio" :disabled="!studioDirty" @click="saveStudio">{{ t('common.actions.save') }}</AppButton>
      </section>
      <section v-if="stage === 'review'" class="space-y-5">
        <header><h2 class="text-xl font-semibold">{{ t('instructor.studio.reviewHeading') }}</h2><p class="mt-2 text-sm text-muted-foreground">{{ t('instructor.studio.reviewHelp') }}</p></header>
        <p class="text-sm">{{ courseStudio?.value.outcome }}</p>
        <div class="flex flex-wrap gap-3"><AppButton type="button" variant="secondary" @click="switchStage('curriculum')">{{ t('instructor.studio.reviewLessons') }}</AppButton><AppButton type="button" variant="secondary" @click="router.push(`/courses/${course.id}`)">{{ t('instructor.studio.preview') }}</AppButton></div>
        <MatchesPanel ref="matchesPanel" :course-id="course.id" :lessons="lessonsInOrder" @credited="onElementUpdated" @edit="editLesson" />
        <LicencePicker :course="course" :lessons="lessonsInOrder" @updated="course = $event" />
        <div class="rounded-xl border border-border bg-card">
          <div class="border-b border-border p-4"><h3 class="font-semibold">{{ t('instructor.studio.learnerFeedback') }}</h3><p class="mt-1 text-xs text-muted-foreground">{{ t('instructor.studio.learnerFeedbackHelp') }}</p></div>
          <div v-if="lessonFeedback.length" class="divide-y divide-border">
            <div v-for="item in lessonFeedback" :key="item.id" class="flex flex-wrap items-start gap-4 p-4">
              <div class="min-w-0 flex-1"><div class="flex flex-wrap items-center gap-2"><span class="text-sm font-medium">{{ item.element_title }}</span><span class="rounded-full bg-muted px-2 py-0.5 text-xs">{{ t('instructor.studio.ratingOutOfFive', { rating: item.rating }) }}</span></div><p v-if="item.comment" class="mt-2 text-sm text-muted-foreground">{{ item.comment }}</p></div>
              <AppButton type="button" variant="secondary" size="sm" @click="improveFromFeedback(item)">{{ t('instructor.studio.improveWithAi') }}</AppButton>
            </div>
          </div>
          <p v-else class="p-4 text-sm text-muted-foreground">{{ t('instructor.studio.noLearnerFeedback') }}</p>
        </div>
        <!-- Completion endorsement policy for the next signed publication -->
        <section class="rounded-xl border border-border bg-card p-5 space-y-4">
          <div class="flex items-start justify-between gap-4">
            <div>
              <h2 class="font-semibold text-foreground">{{ $t('instructor.compose.policyTitle') }}</h2>
              <p class="mt-1 text-sm text-muted-foreground">{{ $t('instructor.compose.policyDescription') }}</p>
            </div>
            <label class="flex shrink-0 items-center gap-2 text-sm text-foreground">
              <input v-model="policyEnabled" type="checkbox" class="h-4 w-4 accent-primary">
              {{ $t('instructor.compose.policyRequire') }}
            </label>
          </div>

          <template v-if="policyEnabled">
            <label class="block max-w-xs text-sm text-foreground">
              <span class="mb-1 block text-xs font-medium text-muted-foreground">{{ $t('instructor.compose.policyThreshold') }}</span>
              <input
                v-model="policyThreshold"
                type="number"
                min="1"
                :max="Math.max(1, policyAttestors.length)"
                class="w-full rounded-lg border border-border bg-background px-3 py-2 text-sm"
              >
            </label>

            <div class="space-y-3">
              <div
                v-for="(attestor, index) in policyAttestors"
                :key="index"
                class="grid gap-2 rounded-lg border border-border/70 p-3 md:grid-cols-[1fr_1fr_auto]"
              >
                <AppInput v-model="attestor.did" :label="$t('instructor.compose.policyAttestorDid')" :placeholder="$t('instructor.compose.policyDidPlaceholder')" />
                <AppInput v-model="attestor.publicKeyHex" :label="$t('instructor.compose.policyAttestorKey')" :placeholder="$t('instructor.compose.policyKeyPlaceholder')" />
                <AppButton class="self-end" size="sm" variant="ghost" @click="removePolicyAttestor(index)">
                  {{ $t('common.actions.remove') }}
                </AppButton>
              </div>
              <AppButton size="sm" variant="secondary" @click="addPolicyAttestor">
                {{ $t('instructor.compose.policyAddAttestor') }}
              </AppButton>
            </div>

            <label class="flex items-start gap-2 text-sm text-foreground">
              <input v-model="policyRequireLeaves" type="checkbox" class="mt-0.5 h-4 w-4 accent-primary">
              <span>
                <span class="block font-medium">{{ $t('instructor.compose.policyRequireLeaves') }}</span>
                <span class="block text-xs text-muted-foreground">{{ $t('instructor.compose.policyEvidenceNote') }}</span>
              </span>
            </label>
          </template>

          <div class="flex items-center gap-3">
            <AppButton size="sm" :loading="policySaving" :disabled="!policyDirty" @click="savePolicy">
              {{ $t('instructor.compose.policySave') }}
            </AppButton>
            <span v-if="policyMessage" class="text-sm text-success-text">{{ policyMessage }}</span>
            <span v-if="policyError" class="text-sm text-error">{{ policyError }}</span>
          </div>
        </section>
        <label class="flex items-start gap-3 text-sm"><input v-model="releaseReviewed" type="checkbox" class="mt-1">{{ t('instructor.studio.releaseReviewed') }}</label>
        <AppButton type="button" :disabled="!releaseReviewed || publishBlockers.length > 0" :loading="publishing" @click="confirmPublish">{{ t('instructor.studio.reviewPublish') }}</AppButton>
      </section>
    <!-- Publish blockers / result -->
    <div v-if="stage === 'review' && publishBlockers.length" class="rounded-lg border border-warning/30 bg-warning/5 px-4 py-3">
      <p class="text-xs font-semibold uppercase tracking-wide text-warning-text mb-1">{{ $t('instructor.compose.beforePublish') }}</p>
      <ul class="text-sm text-warning-text list-disc ps-4">
        <li v-for="b in publishBlockers" :key="b">{{ b }}</li>
      </ul>
    </div>
    <div v-if="publishResult" class="rounded-lg border border-success/20 bg-success/10 px-4 py-3">
      <p class="text-sm font-medium text-success-text">{{ $t('instructor.compose.publishedTitle') }}</p>
      <p class="text-xs text-muted-foreground">{{ $t('instructor.compose.publishedNote') }}</p>
      <details class="mt-1">
        <summary class="cursor-pointer text-xs text-muted-foreground">{{ $t('common.advanced.toggle') }}</summary>
        <p class="mt-1 text-xs text-muted-foreground">
          {{ $t('instructor.compose.fingerprintLabel') }}:
          <code class="font-mono">{{ publishResult.content_hash }}</code>
          ({{ $t('instructor.compose.sizeBytes', { count: publishResult.size }, publishResult.size) }})
        </p>
      </details>
    </div>
    <p v-if="error" class="text-sm text-error">{{ error }}</p>

    <!-- Two-pane: outline | editor -->
    <VideoStudio v-if="stage === 'curriculum' && videoOpen && course && selectedElement" :key="selectedElement.id" :course="course" :lesson="selectedElement" @close="closeVideo" @dirty="editorDirty = $event" @kept="videoKept" />
    <div v-else-if="stage === 'curriculum'" class="space-y-5">
      <div class="flex flex-wrap items-center justify-between gap-3"><h2 class="font-semibold">{{ t('instructor.studio.curriculum') }}</h2><div class="flex flex-wrap gap-2"><AppButton type="button" variant="secondary" :disabled="!draftSupported" data-draft-open @click="openDraftSetup()">{{ selectedElement?.element_type === 'quiz' ? t('instructor.studio.drafts.draftHints') : t('instructor.studio.drafts.draftForLesson') }}</AppButton><AppButton v-if="selectedElement?.element_type === 'text' && hasLessonImages" type="button" variant="secondary" @click="openDraftSetup('image_description')">{{ t('instructor.studio.drafts.draftImage') }}</AppButton><AppButton v-if="selectedElement?.element_type === 'text' || selectedElement?.element_type === 'video'" type="button" variant="secondary" data-video-open @click="openVideo">{{ t('instructor.studio.video.open') }}</AppButton><AppButton type="button" variant="secondary" :disabled="!workflowSupported" @click="openRunSetup">{{ t('instructor.studio.runWorkflow') }}</AppButton></div></div>
      <StudioDraftSetup v-if="showDraftSetup && course && selectedElement && draftSupported" :course-id="course.id" :element-id="selectedElement.id" :key="draftKind ?? selectedElement.id" :kind="draftKind" :element-type="selectedElement.element_type" :content-inline="selectedElement.content_inline" @drafted="drafted" @close="showDraftSetup = false" />
      <StudioDraftPanel v-if="openDraft && !showDraftSetup" :draft="openDraft" :element-title="selectedElement?.title" :draft-dirty="editorDirty" @changed="next => draftChanged(openDraft!.id, next)" @applied="reloadAfterRun" @close="draftClosed = openDraft!.id" />
      <form v-if="showRunSetup" class="rounded-xl border border-border p-5 space-y-4" @submit.prevent="prepareRun">
        <label class="block text-sm"><span class="mb-2 block">{{ t('instructor.studio.workflowName') }}</span><select v-model="selectedWorkflow" required class="w-full rounded-lg border border-border bg-background p-2"><option v-for="item in studio.workflows.value" :key="item.id" :value="item.id">{{ item.value.name }}</option></select></label>
        <AppTextarea v-model="initialPrompt" :label="t('instructor.studio.runPrompt')" :rows="3" :maxlength="16000" />
        <p class="text-xs text-muted-foreground">{{ t('instructor.studio.prepareHelp') }}</p>
        <div class="flex flex-wrap gap-2"><AppButton type="submit" :disabled="!selectedWorkflow" :loading="preparingRun">{{ t('instructor.studio.prepareRun') }}</AppButton><AppButton type="button" variant="ghost" @click="router.push('/instructor/workflows')">{{ t('instructor.studio.manageWorkflows') }}</AppButton></div>
      </form>
      <StudioRunPanel v-if="activeRun" :run-id="activeRun" :draft-dirty="editorDirty" @applied="reloadAfterRun" @close="activeRun = null" />
      <div class="grid grid-cols-1 gap-5 lg:grid-cols-[240px_minmax(0,1fr)]">
      <OutlinePanel
        :course-id="course.id"
        :chapters="chapters"
        :elements="elements"
        :selected-element-id="selectedElement?.id ?? null"
        :flat="kind === 'tutorial'"
        @select="selectElement"
        @changed="reloadOutline"
      />

      <div class="rounded-xl border border-border bg-card p-5">
        <ElementEditorHost
          v-if="selectedElement"
          :key="`${selectedElement.id}:${editorRevision}`"
          :element="selectedElement"
          @dirty="editorDirty = $event"
          @updated="onElementUpdated"
          @deleted="onElementDeleted"
          @preview-verified="refreshIrlPreviewBlockers"
        />
        <EmptyState
          v-else
          :title="$t('instructor.compose.nothingSelectedTitle')"
          :description="$t('instructor.compose.nothingSelectedDesc')"
        />
      </div>
    </div>

      </div>
      </div>
      <footer class="flex flex-wrap items-center justify-between gap-3 border-t border-border bg-card px-4 py-4 sm:px-6">
        <span class="text-xs text-muted-foreground">{{ t('instructor.studio.stageCount', { current: stageIndex + 1, total: 4 }) }} · {{ t(studioDirty || editorDirty ? 'instructor.studio.unsaved' : 'instructor.studio.saved') }}</span>
        <div class="flex gap-2"><AppButton type="button" v-if="stageIndex > 0" variant="secondary" :disabled="savingStudio" @click="switchStage(stages[stageIndex - 1]!.id)">{{ t('common.actions.back') }}</AppButton><AppButton type="button" v-if="stageIndex < 3" :loading="savingStudio" @click="switchStage(stages[stageIndex + 1]!.id)">{{ t('instructor.studio.continueTo', { stage: stages[stageIndex + 1]?.label }) }}</AppButton></div>
      </footer>
    </section>
    <!-- Dialogs -->
    <ConfirmDialog :open="discardEditor" :title="t('instructor.studio.unsaved')" :message="t('instructor.studio.discardMessage')" :confirm-label="t('instructor.studio.discard')" @confirm="resolveEditorLeave(true)" @cancel="resolveEditorLeave(false)" />
    <ConfirmDialog
      :open="showPublishConfirm"
      :title="$t('instructor.compose.confirmPublishTitle')"
      :message="publishMessage"
      :confirm-label="$t('instructor.compose.publish')"
      :loading="publishing"
      @confirm="publish"
      @cancel="showPublishConfirm = false"
    />
    <ConfirmDialog
      :open="showDeleteConfirm"
      :title="$t('instructor.compose.confirmDeleteTitle')"
      :message="$t('instructor.compose.confirmDeleteMessage')"
      :confirm-label="$t('common.actions.delete')"
      confirm-variant="danger"
      :loading="deleting"
      @confirm="deleteCourse"
      @cancel="showDeleteConfirm = false"
    />

    <!-- Metadata editor -->
    <Teleport to="body">
      <div v-if="editingMeta" class="fixed inset-0 z-50 flex items-center justify-center bg-black/40 p-4" @click.self="closeMetaEditor">
        <div class="w-full max-w-2xl rounded-xl border border-border bg-card p-6 space-y-5">
          <div>
            <h2 class="text-lg font-semibold text-foreground">{{ t('instructor.studio.courseSettings') }}</h2>
            <p class="mt-1 text-sm text-muted-foreground">{{ t('instructor.studio.courseSettingsHelp') }}</p>
          </div>
          <AppTabs v-model="metaTab" :tabs="[
            { key: 'details', label: t('instructor.studio.courseDetails') },
            { key: 'tutor', label: t('instructor.studio.learnerAssistance') },
          ]" />
          <div v-if="metaTab === 'details'" class="space-y-4">
            <AppInput v-model="metaTitle" :label="$t('instructor.compose.titleLabel')" />
            <AppTextarea v-model="metaDescription" :label="$t('instructor.compose.descriptionLabel')" :rows="4" />
          </div>
          <div v-else-if="courseStudio" class="space-y-5">
            <label class="flex items-start gap-3 rounded-lg border border-border bg-muted/20 p-4">
              <input v-model="metaTutor.enabled" type="checkbox" class="mt-1">
              <span><span class="block text-sm font-medium">{{ t('instructor.studio.enableTutor') }}</span><span class="mt-1 block text-xs text-muted-foreground">{{ t('instructor.studio.enableTutorHelp') }}</span></span>
            </label>
            <label class="block text-sm">
              <span class="mb-2 block">{{ t('instructor.studio.tutorGuidance') }}</span>
              <select v-model="metaTutor.guidance" :disabled="!metaTutor.enabled" class="w-full rounded-lg border border-border bg-background p-2.5 disabled:opacity-50">
                <option value="socratic">{{ t('instructor.studio.tutorSocratic') }}</option>
                <option value="balanced">{{ t('instructor.studio.tutorBalanced') }}</option>
                <option value="direct">{{ t('instructor.studio.tutorDirect') }}</option>
              </select>
            </label>
            <AppTextarea v-model="metaTutor.initial_prompt" :disabled="!metaTutor.enabled" :label="t('instructor.studio.tutorPrompt')" :rows="6" :maxlength="16000" />
            <p class="text-xs text-muted-foreground">{{ t('instructor.studio.tutorPromptHelp') }}</p>
          </div>
          <div class="flex justify-end gap-2">
            <AppButton v-if="metaTab === 'details'" type="button" variant="danger" @click="editingMeta = false; showDeleteConfirm = true">{{ t('common.actions.delete') }}</AppButton>
            <AppButton type="button" variant="ghost" @click="closeMetaEditor">{{ $t('common.actions.cancel') }}</AppButton>
            <AppButton type="button" :loading="savingMeta || savingStudio" @click="saveMeta">{{ $t('common.actions.save') }}</AppButton>
          </div>
        </div>
      </div>
    </Teleport>
  </div>

  <!-- ── Not found ─────────────────────────────────────────────── -->
  <EmptyState
    v-else
    :title="$t('instructor.compose.notFoundTitle')"
    :description="$t('instructor.compose.notFoundDesc')"
  />

  <AppModal :open="coverOpen" :title="t('instructor.cover.title')" max-width="62rem" mobile-fullscreen @close="coverOpen = false">
    <div v-if="hasImageCover" class="space-y-4" data-cover-image-wins>
      <p class="text-sm text-muted-foreground">{{ t('instructor.cover.imageWins') }}</p>
      <AppButton type="button" variant="secondary" class="min-h-11" @click="coverOpen = false">{{ t('common.actions.close') }}</AppButton>
    </div>
    <template v-else>
      <CoverPicker
        :key="coverRevision"
        :initial="coverInitial"
        :has-cover="course ? Boolean(course.thumbnail_svg) : newCover !== null"
        :saving="savingCover"
        @use="applyCover"
        @remove="removeCover"
        @cancel="coverOpen = false"
      />
      <p v-if="coverError" class="mt-3 text-sm text-error" role="alert">{{ coverError }}</p>
    </template>
  </AppModal>
</template>

<style scoped>
.composer-cover {
  width: 7.5rem;
  aspect-ratio: 16 / 9;
  overflow: hidden;
  border-radius: var(--radius);
  border: 1px solid var(--app-border);
}
.composer-cover--button { display: grid; place-items: center; min-height: 44px; cursor: pointer; }
.composer-cover--button:focus-visible { outline: 2px solid var(--app-ring); outline-offset: 2px; }
.composer-cover--empty {
  display: grid;
  place-items: center;
  padding: 0.25rem;
  border-style: dashed;
  font-size: 0.75rem;
  text-align: center;
  color: var(--app-muted-foreground);
}
.composer-cover__art { display: block; width: 100%; height: 100%; pointer-events: none; }
.composer-cover :deep(svg) { display: block; width: 100%; height: 100%; }
</style>

<script setup lang="ts">
import { ref, useId, onMounted, onUnmounted, computed, watch, nextTick } from 'vue'
import { onBeforeRouteLeave, useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import LessonCredits from '@/components/course/LessonCredits.vue'
import { useAndroidBack } from '@/composables/useAndroidBack'
import { useLocalApi } from '@/composables/useLocalApi'
import { useSentinel } from '@/composables/useSentinel'
import { animateMotion } from '@/composables/useMotion'
import { AppButton, AppModal, AppTextarea, ProvenanceBadge } from '@/components/ui'
import InfoTip from '@/components/ui/InfoTip.vue'
import LearnerTutor from '@/components/course/LearnerTutor.vue'
import MobileTabBar from '@/components/layout/MobileTabBar.vue'
import { useModalFocus } from '@/composables/useModalFocus'
import ReaderFocusControls from '@/components/course/ReaderFocusControls.vue'
import { useLearningPersonalization } from '@/composables/useLearningPersonalization'
import NotesDock from '@/components/notes/NotesDock.vue'
import type { CaptureSource } from '@/components/notes/NoteCapture.vue'
import { formatNoteTime, noteSource, useNotes } from '@/composables/useNotes'
import { usePhoneLayout } from '@/composables/usePhoneLayout'
import { useKeyboardShortcuts } from '@/composables/useKeyboardShortcuts'
import { COMMAND_ICONS, named, provideCommands } from '@/composables/useCommands'
import SentinelIntro from '@/components/integrity/SentinelIntro.vue'
import { useReadingPosition } from '@/composables/useReadingPosition'
import { useReadingMode } from '@/composables/useReadingMode'
import { useChat } from '@/composables/useChat'
import { useChatAvailability } from '@/composables/useChatAvailability'
import { useChatOffer, useChatRestriction } from '@/composables/useChatOffers'
import { resolveElementBinding, type ElementHostContext } from '@/components/course/elementRegistry'
import { useCourseCompletion } from '@/composables/useCourseCompletion'
import { useHaptics } from '@/composables/useHaptics'
import { announceCredentialsChanged } from '@/composables/credentialEvents'
import { getProfileSessionToken } from '@/composables/profileSession'
import type {
  Chapter,
  CompletionWitnessResult,
  Course,
  Note,
  Element,
  ElementProgress,
  ElementSkillTag,
  Enrollment,
  QuizResult,
  ResumeLesson,
  UpdateProgressRequest,
} from '@/types'

const { invoke } = useLocalApi()
const { t } = useI18n()
const route = useRoute()
const router = useRouter()
const courseCompletion = useCourseCompletion()
const haptics = useHaptics()

const phone = usePhoneLayout()
const learningPrefs = useLearningPersonalization()
const chat = useChat()
const { panelOpen: chatOpen, setOpen: setChatOpen } = chat
const { restricted: chatRestricted } = useChatAvailability()
const sentinel = useSentinel()
const courseNotesApi = useNotes()

// Notes beside the lesson, overflow menu, live video timestamp & sub-screen anchors
const notesOpen = ref(false)
const footerMenuOpen = ref(false)
const footerMenuRef = ref<HTMLElement | null>(null)
const courseNotesList = ref<Note[]>([])
const videoTime = ref(0)
const videoDuration = ref(0)
const videoChapterTitle = ref<string | null>(null)
const videoInitialTimestamp = ref<number | null>(null)
const videoSeekRequest = ref<{ seconds: number; nonce: number } | null>(null)
let videoSeekNonce = 0
/** The headings of a reading, which a note can point at. */
const sections = ref<{ slug: string; label: string }[]>([])
const sectionInView = ref<{ slug: string; label: string } | null>(null)
/** Text selected in the lesson, which a note can quote. */
const selectedText = ref('')
const pendingSectionSlug = ref<string | null>(null)

function slugifyHeading(text: string): string {
  return text
    .toLowerCase()
    .trim()
    .replace(/[^\p{L}\p{N}\s-]/gu, '')
    .replace(/\s+/g, '-')
    .slice(0, 64)
}

function scanSubscreenHeadings() {
  const container = lessonContent.value
  if (!container || isVideoElement.value) {
    sections.value = []
    return
  }
  const headings = Array.from(container.querySelectorAll('h1, h2, h3, h4'))
  const seen = new Map<string, number>()
  const opts: typeof sections.value = []
  for (const h of headings) {
    const label = h.textContent?.trim() ?? ''
    if (!label) continue
    const base = slugifyHeading(label) || `section-${opts.length + 1}`
    const count = seen.get(base) ?? 0
    seen.set(base, count + 1)
    const slug = count === 0 ? base : `${base}-${count + 1}`
    h.setAttribute('data-note-anchor', slug)
    opts.push({ slug, label })
  }
  sections.value = opts
  if (pendingSectionSlug.value) {
    const target = pendingSectionSlug.value
    pendingSectionSlug.value = null
    scrollToSubscreen(target)
  }
}

function scrollToSubscreen(slug: string) {
  const container = lessonContent.value
  if (!container) return
  const escaped = typeof CSS !== 'undefined' && typeof CSS.escape === 'function' ? CSS.escape(slug) : slug
  const el = container.querySelector<HTMLElement>(`[data-note-anchor="${escaped}"]`)
  if (!el) return
  el.scrollIntoView({ behavior: 'smooth', block: 'center' })
  el.classList.add('note-anchor-flash')
  window.setTimeout(() => el.classList.remove('note-anchor-flash'), 1800)
}

function onVideoTimeUpdate(seconds: number, duration: number, chapterTitle: string | null) {
  videoTime.value = seconds
  videoDuration.value = duration
  videoChapterTitle.value = chapterTitle
}

function onVideoAddNote(payload: { seconds: number; duration: number; chapterTitle: string | null }) {
  videoTime.value = payload.seconds
  videoDuration.value = payload.duration
  videoChapterTitle.value = payload.chapterTitle
  notesOpen.value = true
}

function openNotes() {
  footerMenuOpen.value = false
  scanSubscreenHeadings()
  notesOpen.value = true
}

// Here a quick note is one on this lesson, at the place the learner has reached.
useKeyboardShortcuts().registerAction('quick-note', openNotes, { when: () => !chatRestricted.value })
provideCommands(() => [
  !chatRestricted.value && { id: 'quick-note', group: currentElement.value?.title ?? '', icon: COMMAND_ICONS.note, run: openNotes, ...named('omni.do.noteOnLesson', 'omni.words.note') },
])

/** The heading the learner is reading under: the last one above the middle of the lesson. */
function findSectionInView() {
  const container = lessonContent.value
  const view = lessonScroller.value?.getBoundingClientRect()
  if (!container || !view || !sections.value.length) {
    sectionInView.value = null
    return
  }
  const middle = view.top + view.height / 2
  const above = Array.from(container.querySelectorAll<HTMLElement>('[data-note-anchor]'))
    .filter(heading => heading.getBoundingClientRect().top <= middle)
    .pop()
  sectionInView.value = sections.value.find(section => section.slug === above?.dataset.noteAnchor) ?? null
}

/** Keeps the last text selected in the lesson, since typing a note moves the selection. */
function rememberSelection() {
  const selection = window.getSelection()
  const text = selection?.toString().trim()
  if (text && lessonContent.value?.contains(selection?.anchorNode ?? null)) selectedText.value = text.slice(0, 2000)
}

function closeFooterMenuOnClickOutside(e: MouseEvent) {
  if (footerMenuOpen.value && footerMenuRef.value && !footerMenuRef.value.contains(e.target as Node)) {
    footerMenuOpen.value = false
  }
}

const courseId = route.params.id as string

const course = ref<Course | null>(null)
const chapters = ref<Chapter[]>([])
const elements = ref<Record<string, Element[]>>({})
const enrollment = ref<Enrollment | null>(null)
const progress = ref<Record<string, ElementProgress>>({})
const loading = ref(true)
const feedbackFormId = useId()
const feedbackOpen = ref(false)
const feedbackRating = ref(0)
const feedbackComment = ref('')
const feedbackSaving = ref(false)
const feedbackSaved = ref(false)
const feedbackError = ref('')

function openFeedback() {
  feedbackRating.value = 0
  feedbackComment.value = ''
  feedbackSaved.value = false
  feedbackError.value = ''
  feedbackOpen.value = true
}

async function submitFeedback() {
  if (!currentElement.value || feedbackRating.value === 0) return
  const editor = document.activeElement
  if (editor instanceof HTMLTextAreaElement && editor.form?.id === feedbackFormId) editor.blur()
  feedbackSaving.value = true
  feedbackError.value = ''
  try {
    await invoke('studio_submit_lesson_feedback', {
      courseId,
      elementId: currentElement.value.id,
      rating: feedbackRating.value,
      comment: feedbackComment.value.trim(),
    })
    feedbackSaved.value = true
  } catch (value) {
    feedbackError.value = String(value)
  } finally {
    feedbackSaving.value = false
  }
}

// Auto-earn completion claim
interface UnmetElement {
  element_id: string
  title: string
  element_type: string
  best_score: number | null
  required_score: number
}
interface CourseCompletionStatus {
  ready: boolean
  missing_elements: string[]
  required_count: number
  preview: { leaves: string[]; root: string } | null
  unmet_elements: UnmetElement[]
}
const completionStatus = ref<CourseCompletionStatus | null>(null)
const claiming = ref(false)
const claimError = ref<string | null>(null)
const claimTxHash = ref<string | null>(null)
const claimCredentialIds = ref<string[]>([])
const completionReceipt = ref<CompletionWitnessResult | null>(null)

async function refreshCompletionStatus() {
  try {
    completionStatus.value = await invoke<CourseCompletionStatus>('get_course_completion_status', { courseId })
  } catch (e) {
    console.error('completion status failed:', e)
  }
}

async function claimCredential() {
  claiming.value = true
  claimError.value = null
  try {
    const result = await invoke<CompletionWitnessResult>(
      'claim_course_completion',
      { courseId, timestampMs: Date.now() },
    )
    claimTxHash.value = result.tx_hash
    completionReceipt.value = result
    claimCredentialIds.value = result.credential_ids ?? []
    if (claimCredentialIds.value.length) announceCredentialsChanged()
    return result
  } catch (e) {
    claimError.value = String(e)
  } finally {
    claiming.value = false
  }
}

// Set once we've minted (auto or manual) for this session so the auto-mint
// trigger in markComplete fires at most once per visit.
const autoMintFired = ref(false)

// Every element is a standards package: finishing the course earns no
// credential, because a package result is a self-report from its own script.
const isPackageOnlyCourse = computed(() =>
  flatElements.value.length > 0 && flatElements.value.every(item => item.element.element_type === 'package'),
)
const packageCourseComplete = ref(false)

// Claim the completion credentials and raise the celebration modal. Skills are
// minted by default at the end of a course/tutorial, so this runs automatically
// when the final element completes (see markComplete) — the "Get completion
// credential" button and "Finish Course" reuse it. Best-effort: never block on
// it. claim_course_completion always issues local credentials (even for
// content-only courses); on-chain anchoring is an upgrade, not required. We do
// NOT navigate away — the modal's "View credential" / "Continue" own that.
async function mintAndCelebrate() {
  if (claiming.value) return
  autoMintFired.value = true
  // A course made only of package elements issues no credential: package
  // results are self-reported. Say so instead of asking for one.
  if (isPackageOnlyCourse.value) {
    packageCourseComplete.value = true
    return
  }
  const session = getProfileSessionToken()
  await refreshCompletionStatus()
  if (!session || session !== getProfileSessionToken()) return
  claimTxHash.value = null
  claimCredentialIds.value = []
  completionReceipt.value = null
  const receipt = await claimCredential()
  if (session !== getProfileSessionToken()) return

  courseCompletion.open({
    courseTitle: course.value?.title ?? t('learn.player.courseFallback'),
    courseId,
    skillIds: course.value?.skill_ids ?? [],
    txHash: claimTxHash.value,
    credentialIds: claimCredentialIds.value,
    claimId: receipt?.claim_id,
    witnessStatus: receipt?.witness_status,
    endorsementRequest: receipt?.endorsement_request ?? null,
    endorsementMissingEvidence: receipt?.endorsement_missing_evidence ?? [],
    isTutorial: isTutorial.value,
    unmetElements: completionStatus.value?.unmet_elements ?? [],
    enrollmentId: enrollment.value?.id,
  })
}

// "Finish Course" on the last element: mark the final content element
// complete (so the course can qualify), then mint. (markComplete also
// auto-mints, but a content element the user hasn't explicitly completed
// needs the mark first.)
async function finishCourse() {
  if (
    enrollment.value &&
    isContentElement.value &&
    currentElement.value &&
    elementStatus(currentElement.value.id) !== 'completed'
  ) {
    await markComplete()
  }
  // markComplete auto-mints when it completes the final element; only mint
  // here if it didn't (e.g. the course was already fully complete).
  if (!autoMintFired.value) await mintAndCelebrate()
}

const sentinelStarted = ref(false)
const monitoringError = ref<string | null>(null)
const monitoringPending = ref(false)
const monitoringRetry = ref(0)
let disposed = false
const downloadingElementId = ref<string | null>(null)
const downloadError = ref<string | null>(null)

// Camera verification — see docs/sentinel.md §Camera. Opt-in only; all
// processing is on-device, no frames stored or sent. Two cadences:
//   - gaze (second-device / look-away): fast, to catch brief glances.
//   - face identity (LBP): slower; identity doesn't change tick-to-tick
//     and the LBP pass is synchronous, so we run it less often.
const GAZE_LOOP_INTERVAL_MS = 1000
const FACE_ID_LOOP_INTERVAL_MS = 3000
const cameraVideoRef = ref<HTMLVideoElement | null>(null)
const cameraStream = ref<MediaStream | null>(null)
const cameraError = ref<string | null>(null)
const cameraStarting = ref(false)
const lastFacePresent = ref<boolean | null>(null)
let gazeLoopTimer: ReturnType<typeof setInterval> | null = null
let faceIdLoopTimer: ReturnType<typeof setInterval> | null = null
let gazeInFlight = false
let cameraGeneration = 0

const activeChapter = ref<string | null>(null)
const activeElement = ref<string | null>(null)

const currentElement = computed(() => {
  if (!activeChapter.value || !activeElement.value) return null
  return elements.value[activeChapter.value]?.find(e => e.id === activeElement.value) ?? null
})

const currentChapter = computed(() => {
  if (!activeChapter.value) return null
  return chapters.value.find(c => c.id === activeChapter.value) ?? null
})

type FlatCourseElement = {
  chapterId: string
  chapterTitle: string
  element: Element
}

const flatElements = computed<FlatCourseElement[]>(() => {
  const out: FlatCourseElement[] = []
  for (const ch of chapters.value) {
    for (const el of elements.value[ch.id] ?? []) {
      out.push({ chapterId: ch.id, chapterTitle: ch.title, element: el })
    }
  }
  return out
})

watch(activeElement, element => {
  if (element && route.params.id === courseId && element !== route.query?.element) {
    void router.replace({ path: route.path, query: { ...route.query, element }, hash: route.hash })
  }
})

// Every lesson opened becomes the enrolment's last lesson, so the course
// reopens there on any of the learner's devices.
watch(activeElement, elementId => {
  const enrollmentId = enrollment.value?.id
  if (!elementId || !enrollmentId) return
  invoke('record_last_lesson', { enrollmentId, elementId })
    .catch(e => console.warn('Failed to record the last lesson:', e))
})

// Moving between lessons keeps the learner's place in the course: the next
// lesson arrives from the end of the reading direction, the previous one from
// its start. Decorative only: the lesson is rendered and usable at once, and
// Reduced and Off show it without movement.
const lessonBody = ref<HTMLElement | null>(null)
watch(activeElement, async (next, previous) => {
  if (!next || !previous || next === previous) return
  const from = flatElements.value.findIndex(item => item.element.id === previous)
  const to = flatElements.value.findIndex(item => item.element.id === next)
  if (from < 0 || to < 0) return
  await nextTick()
  const body = lessonBody.value
  if (!body) return
  const inline = getComputedStyle(body).direction === 'rtl' ? -1 : 1
  const offset = (to > from ? 16 : -16) * inline
  animateMotion(body, [{ opacity: 0, transform: `translateX(${offset}px)` }, { opacity: 1, transform: 'none' }], 'base')
})

// Reading mode: in a text lesson on a phone the header and footer overlay the
// lesson and leave while the learner reads down; a 4 px rail stays.
const playerHeader = ref<HTMLElement | null>(null)
const playerFooter = ref<HTMLElement | null>(null)
const lessonContent = ref<HTMLElement | null>(null)
const lessonScroller = computed(() => phone.value ? lessonBody.value : lessonContent.value)
const loadedText = ref<string | null>(null)
watch(activeElement, () => { loadedText.value = null })
const readyReading = computed(() => {
  const id = loadedText.value
  return id && id === activeElement.value && elementStatus(id) !== 'completed' ? id : null
})
const recordReadingScroll = useReadingPosition(courseId, readyReading, lessonScroller, () => reading.reveal())
// Capture the final offset before navigation changes the scroller’s layout.
onBeforeRouteLeave(() => { recordReadingScroll() })
watch(activeElement, recordReadingScroll, { flush: 'pre' })
const reading = useReadingMode({
  scroller: lessonScroller,
  onPositionChange: recordReadingScroll,
  header: playerHeader,
  footer: playerFooter,
  lessonType: computed(() => currentElement.value?.element_type),
  // With notes open below it, the lesson and its bars share what is left.
  phone: computed(() => phone.value && !notesOpen.value),
  lessonKey: computed(() => currentElement.value?.id),
  autoHide: learningPrefs.focusAutoHideChrome,
})
const focusModeActive = computed(() => learningPrefs.focusMode.value && !sentinelStarted.value)
const dimDistractions = computed(() => learningPrefs.focusDimDistractions.value && !isAssessment.value)
const readingActive = reading.active
const chromeHidden = computed(() => reading.active.value && !reading.shown.value)
const readingInsets = computed(() => readingActive.value
  ? { '--reading-top': `${reading.insets.value.top}px`, '--reading-bottom': `${reading.insets.value.bottom}px` }
  : undefined)

watch(() => [notesOpen.value, lessonScroller.value, sections.value] as const, ([open, scroller], _, onCleanup) => {
  if (!open) return
  findSectionInView()
  rememberSelection()
  scroller?.addEventListener('scroll', findSectionInView, { passive: true })
  document.addEventListener('selectionchange', rememberSelection)
  onCleanup(() => {
    scroller?.removeEventListener('scroll', findSectionInView)
    document.removeEventListener('selectionchange', rememberSelection)
  })
})

const noteCaptureSource = computed<CaptureSource>(() => {
  const video = isVideoElement.value && videoDuration.value > 0
  const section = sectionInView.value
  return {
    courseId,
    elementId: currentElement.value?.id ?? null,
    title: currentElement.value?.title ?? '',
    place: video
      ? { seconds: videoTime.value, duration: videoDuration.value, label: videoChapterTitle.value, section: null }
      : section && { seconds: null, duration: null, label: section.label, section: section.slug },
  }
})

const activeFlatIndex = computed(() => {
  if (!activeElement.value) return -1
  return flatElements.value.findIndex(item => item.element.id === activeElement.value)
})

const hasPrevElement = computed(() => activeFlatIndex.value > 0)
const hasNextElement = computed(() => activeFlatIndex.value >= 0 && activeFlatIndex.value < flatElements.value.length - 1)

const isAssessment = computed(() => {
  if (!currentElement.value) return false
  return isAssessmentElement(currentElement.value.element_type)
})

// Chat: offer the current text lesson, and unmount chat entirely while an
// assessment element (quiz, essay, interactive, plugin) is open.
useChatOffer(computed(() => {
  const el = currentElement.value
  if (!el || el.element_type !== 'text') return null
  return { kind: 'lesson', course_id: courseId, element_id: el.id, label: el.title }
}))
useChatRestriction(isAssessment)
/** A quiz has its own steps between questions: the footer says which step it
    takes, and stands back until the quiz is finished. */
const stepLabels = computed(() => isAssessment.value
  ? { previous: t('learn.package.previousLesson'), next: t('learn.package.nextLesson') }
  : { previous: t('learn.player.previous'), next: t('common.actions.next') })
const stepIsSecondary = computed(() => isAssessment.value && !!currentElement.value && elementStatus(currentElement.value.id) !== 'completed')
let routeResumeGeneration = 0
watch(() => route.query?.element, async (element) => {
  if (loading.value || typeof element !== 'string' || !element || element === activeElement.value) return
  const generation = ++routeResumeGeneration
  const session = getProfileSessionToken()
  try {
    const resolved = await invoke<ResumeLesson | null>('resume_lesson', {
      courseId,
      elementId: element,
    })
    if (disposed || generation !== routeResumeGeneration || session !== getProfileSessionToken()) return
    if (resolved) {
      selectElement(resolved.chapter_id, resolved.element_id)
    }
  } catch (e) {
    console.warn('Failed to resolve requested lesson:', e)
  }
})

// Whether the current element type supports "Mark Complete" manually
const isContentElement = computed(() => {
  if (!currentElement.value) return false
  const t = currentElement.value.element_type
  return t === 'video' || t === 'text' || t === 'pdf' || t === 'downloadable' || t === 'interactive'
})

// Manual-completion lessons show the quiet "Mark complete" button directly in
// the bottom bar; videos auto-complete on finish (with a manual override inside `⋯`).
const showsInlineMarkComplete = computed(() => {
  if (!currentElement.value) return false
  const t = currentElement.value.element_type
  return t === 'text' || t === 'pdf' || t === 'downloadable' || t === 'interactive'
})

const canUseNotes = computed(() => !!currentElement.value && !isAssessment.value && !sentinelStarted.value)
const lessonNotes = computed(() => {
  const elId = currentElement.value?.id
  if (!elId) return []
  return courseNotesList.value.filter(n => n.element_id === elId)
})

let notesLoadGeneration = 0
async function refreshCourseNotes() {
  if (isAssessment.value || sentinelStarted.value) {
    courseNotesList.value = []
    return
  }
  const gen = ++notesLoadGeneration
  try {
    const list = await courseNotesApi.forCourse(courseId)
    if (gen === notesLoadGeneration) {
      courseNotesList.value = Array.isArray(list) ? list : []
    }
  } catch {
    if (gen === notesLoadGeneration) courseNotesList.value = []
  }
}

watch(
  () => [courseNotesApi.revision.value, isAssessment.value, sentinelStarted.value],
  () => { void refreshCourseNotes() },
  { immediate: true },
)

watch(activeElement, () => {
  videoTime.value = 0
  videoDuration.value = 0
  videoChapterTitle.value = null
  sections.value = []
  sectionInView.value = null
  selectedText.value = ''
  footerMenuOpen.value = false
})

// Once the enrollment is completed, assessment responses are locked: the
// learner can review their past answers but not re-submit them.
const courseCompleted = computed(() => enrollment.value?.status === 'completed')

// Tutorials omit the desktop chapter sidebar. The phone header still owns navigation.
const isTutorial = computed(() => course.value?.kind === 'tutorial')

// Widen the content column for video so large displays don't leave
// huge dead margins around the player. Other element types stay at the
// readable text width.
const isVideoElement = computed(() => currentElement.value?.element_type === 'video')

// Plugin elements render a sandboxed iframe that manages its own layout — it
// must fill the whole content area with no host padding (same as video).
const isPluginElement = computed(() => currentElement.value?.element_type === 'plugin')

// Element types that should get an edge-to-edge content area (no host padding),
// letting the renderer own all available space on desktop and mobile.
// Package elements run in their own player with a frame that fills the area.
const isPackageElement = computed(() => currentElement.value?.element_type === 'package')

const isFullBleedElement = computed(() => isVideoElement.value || isPluginElement.value || isPackageElement.value)

// Check if an element type is MCQ
function isMcqType(type: string): boolean {
  return type === 'objective_single_mcq' || type === 'objective_multi_mcq' || type === 'subjective_mcq'
}

// Check if assessment element (Sentinel activates for these). Plugin elements
// are included because graded plugins (code editors) mint credentials and are
// monitored + integrity-bound just like a native assessment.
function isAssessmentElement(type: string): boolean {
  return isMcqType(type) || type === 'essay' || type === 'quiz' || type === 'assessment' || type === 'interactive' || type === 'plugin'
}

// Total progress stats
const totalElements = computed(() => {
  let count = 0
  for (const chElems of Object.values(elements.value)) {
    count += chElems.length
  }
  return count
})

const completedElements = computed(() => {
  let count = 0
  for (const p of Object.values(progress.value)) {
    if (p.status === 'completed') count++
  }
  return count
})

const progressPercent = computed(() => {
  if (totalElements.value === 0) return 0
  return Math.round((completedElements.value / totalElements.value) * 100)
})

// You can only finish once the course is actually complete: every element
// done, or just the current last *content* element outstanding (which Finish
// itself marks complete). A still-incomplete element (incl. an unpassed
// assessment, which stays non-'completed') keeps Finish disabled.
const canFinish = computed(() => {
  const total = totalElements.value
  if (total === 0) return false
  const done = completedElements.value
  if (done >= total) return true
  return done === total - 1 && isLastElement.value && isContentElement.value
})

// Check if current element is the very last in the course
const isLastElement = computed(() => {
  if (!activeChapter.value || !activeElement.value) return false
  const lastCh = chapters.value[chapters.value.length - 1]
  if (!lastCh || lastCh.id !== activeChapter.value) return false
  const chElems = elements.value[lastCh.id]
  if (!chElems || chElems.length === 0) return false
  return chElems[chElems.length - 1]?.id === activeElement.value
})

const skillTagsByElementId = ref<Record<string, ElementSkillTag[]>>({})
const skillTagRequests = new Set<string>()

const elementSkills = computed<ElementSkillTag[]>(() => {
  if (!currentElement.value) return []
  return skillTagsByElementId.value[currentElement.value.id] ?? []
})

watch(currentElement, async (element, _, onCleanup) => {
  if (!element) return
  if (Object.prototype.hasOwnProperty.call(skillTagsByElementId.value, element.id)) return
  if (skillTagRequests.has(element.id)) return

  let current = true
  onCleanup(() => { current = false })
  const session = getProfileSessionToken()
  if (!session) return
  skillTagRequests.add(element.id)
  try {
    const tags = await invoke<ElementSkillTag[]>('list_element_skill_tags', {
      elementId: element.id,
    })
    if (!current || disposed || session !== getProfileSessionToken()) return
    skillTagsByElementId.value = {
      ...skillTagsByElementId.value,
      [element.id]: Array.isArray(tags) ? tags : [],
    }
  } catch (e: unknown) {
    console.warn('Failed to load element skill tags:', e)
  } finally {
    skillTagRequests.delete(element.id)
  }
})

onMounted(async () => {
  window.addEventListener('keydown', onGlobalKeydown)
  document.addEventListener('click', closeFooterMenuOnClickOutside)
  const rawT = Number(route.query?.t)
  if (Number.isFinite(rawT) && rawT > 0) {
    videoInitialTimestamp.value = rawT
  }
  if (typeof route.query?.section === 'string' && route.query.section.trim()) {
    pendingSectionSlug.value = route.query.section.trim()
  }
  try {
    const [c, chs, enrollments] = await Promise.all([
      invoke<Course>('get_course', { courseId }),
      invoke<Chapter[]>('list_chapters', { courseId }),
      invoke<Enrollment[]>('list_enrollments'),
    ])
    course.value = c
    chapters.value = chs
    enrollment.value = enrollments.find(e => e.course_id === courseId) ?? null

    // Load elements
    for (const ch of chs) {
      elements.value[ch.id] = await invoke<Element[]>('list_elements', { chapterId: ch.id }).catch(() => [])
    }

    // Tutorials auto-enroll silently so progress tracks without the
    // user having to click "Enroll". Clicking a tutorial on the home
    // page goes straight to the player — no detail/enrollment gate.
    if (!enrollment.value && c.kind === 'tutorial') {
      try {
        enrollment.value = await invoke<Enrollment>('enroll', { courseId })
      } catch (e) {
        console.warn('Tutorial auto-enroll failed (non-blocking):', e)
      }
    }

    // Load progress if enrolled
    if (enrollment.value) {
      try {
        const p = await invoke<ElementProgress[]>('get_progress', { enrollmentId: enrollment.value.id })
        for (const ep of p) {
          progress.value[ep.element_id] = ep
        }
      } catch { /* no progress yet */ }

      // Sentinel is NOT started here. Monitoring begins only when an
      // assessment element is actually displayed — see the watcher below.
      // Starting on mount meant keystrokes, mouse movement and (when opted in)
      // the camera were captured while a learner read a text page, which is
      // monitoring with nothing to monitor for.
      await refreshCompletionStatus()
    }

    // The backend owns the resume order: the lesson the URL names (a chat
    // citation, a shared link), the last lesson opened, the first incomplete
    // lesson, the first lesson.
    const requested = route.query?.element
    const resume = await invoke<ResumeLesson | null>('resume_lesson', {
      courseId,
      elementId: typeof requested === 'string' ? requested : null,
    })
    if (resume) {
      activeChapter.value = resume.chapter_id
      activeElement.value = resume.element_id
    }
  } catch (e) {
    console.error('Failed to load course:', e)
  } finally {
    loading.value = false
  }
})

// Sentinel follows the element, not the course.
//
// It starts when an assessment element is displayed and stops when the learner
// leaves it, so a session's boundaries are the thing being assessed. Reading
// pages, videos and discussion are not monitored at all.
watch([currentElement, enrollment, monitoringRetry], async (_, __, onCleanup) => {
  let current = true
  onCleanup(() => { current = false })
  const el = currentElement.value
  const shouldMonitor = !!el && !!enrollment.value && sentinel.isAssessmentElement(el.element_type)
  monitoringPending.value = true
  try {
    if (shouldMonitor) {
      await sentinel.start(enrollment.value!.id)
      if (!current || disposed) return
      sentinelStarted.value = sentinel.isActive.value
      if (el && sentinelStarted.value) sentinel.setElement(el.id, el.element_type)
    } else {
      sentinelStarted.value = false
      stopCameraCapture()
      // Stop even when startup has not returned yet. This invalidates queued
      // startup before it can attach listeners to a non-assessment element.
      await sentinel.stop()
    }
    if (current && !disposed) monitoringError.value = null
  } catch (e) {
    if (current && !disposed) {
      monitoringError.value = String(e)
      sentinelStarted.value = false
    }
  } finally {
    if (current && !disposed) monitoringPending.value = false
  }

  if (!current || disposed) return
  downloadError.value = null
  void markInProgress()
}, { immediate: true })

onUnmounted(() => {
  disposed = true
  window.removeEventListener('keydown', onGlobalKeydown)
  document.removeEventListener('click', closeFooterMenuOnClickOutside)
  stopCameraCapture()
  void sentinel.stop().catch(e => console.warn('Course monitoring cleanup failed', e))
})

async function enableCamera() {
  if (disposed || !sentinelStarted.value || cameraStream.value || cameraStarting.value) return
  const generation = ++cameraGeneration
  const isCurrent = () => !disposed && generation === cameraGeneration && sentinelStarted.value
  cameraError.value = null
  cameraStarting.value = true
  try {
    const stream = await navigator.mediaDevices.getUserMedia({
      video: { width: 320, height: 240, facingMode: 'user' },
      audio: false,
    })
    if (!isCurrent()) {
      for (const track of stream.getTracks()) track.stop()
      return
    }
    cameraStream.value = stream
    sentinel.reportCameraDevice(stream.getVideoTracks?.()[0]?.label ?? null)
    // Wait a tick so the <video> element is rendered under v-if before attach.
    await new Promise(resolve => setTimeout(resolve, 0))
    if (!isCurrent()) return
    const video = cameraVideoRef.value
    if (video) {
      video.srcObject = stream
      video.muted = true
      await video.play().catch(() => { /* autoplay rules — loop will retry */ })
    }
    if (!isCurrent()) return
    sentinel.setCameraOptedIn(true)
    startFaceLoop()
  } catch (e) {
    if (isCurrent()) {
      cameraError.value = e instanceof Error ? e.message : t('learn.player.cameraUnavailable')
      releaseCameraStream()
    }
  } finally {
    if (generation === cameraGeneration) cameraStarting.value = false
  }
}

function disableCamera() {
  stopCameraCapture()
  sentinel.setCameraOptedIn(false)
}

function stopCameraCapture() {
  cameraGeneration++
  cameraStarting.value = false
  stopFaceLoop()
  releaseCameraStream()
  lastFacePresent.value = null
}

function releaseCameraStream() {
  if (cameraStream.value) {
    for (const track of cameraStream.value.getTracks()) track.stop()
    cameraStream.value = null
  }
  if (cameraVideoRef.value) cameraVideoRef.value.srcObject = null
}

function startFaceLoop() {
  if (gazeLoopTimer || faceIdLoopTimer) return
  const generation = cameraGeneration
  // Fast gaze loop — catches brief look-aways. Backend YuNet + head-pose;
  // an in-flight guard prevents pile-up if a tick is slower than the
  // interval (e.g. on mobile).
  gazeLoopTimer = setInterval(() => {
    const video = cameraVideoRef.value
    if (!video || gazeInFlight) return
    gazeInFlight = true
    void sentinel.scoreGaze(video).finally(() => {
      if (generation === cameraGeneration) gazeInFlight = false
    })
  }, GAZE_LOOP_INTERVAL_MS)
  // Slower LBP identity/presence loop (synchronous, advisory).
  faceIdLoopTimer = setInterval(() => {
    const video = cameraVideoRef.value
    if (!video) return
    lastFacePresent.value = sentinel.verifyFace(video).present
  }, FACE_ID_LOOP_INTERVAL_MS)
}

function stopFaceLoop() {
  if (gazeLoopTimer) { clearInterval(gazeLoopTimer); gazeLoopTimer = null }
  if (faceIdLoopTimer) { clearInterval(faceIdLoopTimer); faceIdLoopTimer = null }
  gazeInFlight = false
}

function selectElement(chapterId: string, elementId: string) {
  activeChapter.value = chapterId
  activeElement.value = elementId
}

/** Opens the lesson (and jumps to exact video timestamp or sub-screen section) for a note. */
function jumpToNote(note: Note) {
  notesOpen.value = false
  mobileNavOpen.value = false
  if (note.element_id && note.element_id !== activeElement.value) {
    const item = flatElements.value.find(entry => entry.element.id === note.element_id)
    if (item) {
      if (note.video_timestamp_seconds != null) {
        videoInitialTimestamp.value = note.video_timestamp_seconds
      }
      if (note.anchor_subscreen) {
        pendingSectionSlug.value = note.anchor_subscreen
      }
      selectElement(item.chapterId, item.element.id)
    } else if (note.source_course_id !== courseId) {
      // Filed here, written in another course.
      const source = noteSource(note)
      if (source) void router.push(source)
    }
    return
  }
  if (note.video_timestamp_seconds != null) {
    videoSeekRequest.value = { seconds: note.video_timestamp_seconds, nonce: ++videoSeekNonce }
  } else if (note.anchor_subscreen) {
    scanSubscreenHeadings()
    scrollToSubscreen(note.anchor_subscreen)
  }
}

const showTabs = ref(false)
const sidebarOpen = ref(true)
const chapterPanelId = useId()
const closeChapterNav = ref<HTMLButtonElement | null>(null)
const openChapterNav = ref<HTMLButtonElement | null>(null)

async function setChapterNavOpen(open: boolean) {
  sidebarOpen.value = open
  await nextTick()
  const toggle = open ? closeChapterNav.value : openChapterNav.value
  toggle?.focus()
}

const tabsAllowed = computed(() => phone.value && !!currentElement.value && !isAssessment.value && !sentinelStarted.value)
watch(tabsAllowed, allowed => { if (!allowed) showTabs.value = false })
useAndroidBack(showTabs, () => { showTabs.value = false })
const drawer = ref<HTMLElement | null>(null)
const mobileNavOpen = ref(false)
useModalFocus(() => mobileNavOpen.value, drawer, () => { mobileNavOpen.value = false })
const wideLayout = window.matchMedia('(min-width: 1024px)')
function closeNarrowDrawer() { mobileNavOpen.value = false }
wideLayout.addEventListener('change', closeNarrowDrawer)
onUnmounted(() => wideLayout.removeEventListener('change', closeNarrowDrawer))
useAndroidBack(mobileNavOpen, () => { mobileNavOpen.value = false })
useAndroidBack(() => phone.value && !chatRestricted.value && chatOpen.value, () => setChatOpen(false))

const expandedChapters = ref<Set<string>>(new Set())
const desktopCollapsedChapters = ref<Set<string>>(new Set())

function chapterCompletedCount(chapterId: string): number {
  const list = elements.value[chapterId] ?? []
  let done = 0
  for (const el of list) {
    if (elementStatus(el.id) === 'completed') done++
  }
  return done
}

function isChapterComplete(chapterId: string): boolean {
  const list = elements.value[chapterId] ?? []
  return list.length > 0 && chapterCompletedCount(chapterId) === list.length
}

function openMobileNav(event: MouseEvent) {
  // WebKit does not focus a clicked button before the dialog captures its opener.
  if (event.currentTarget instanceof HTMLElement) event.currentTarget.focus({ preventScroll: true })
  // Expand the chapter the learner is currently in so it's visible on open.
  expandedChapters.value = new Set(activeChapter.value ? [activeChapter.value] : [])
  mobileNavOpen.value = true
}

function toggleChapterExpanded(chapterId: string) {
  const next = new Set(expandedChapters.value)
  if (next.has(chapterId)) next.delete(chapterId)
  else next.add(chapterId)
  expandedChapters.value = next
}

function toggleDesktopChapter(chapterId: string) {
  const next = new Set(desktopCollapsedChapters.value)
  if (next.has(chapterId)) next.delete(chapterId)
  else next.add(chapterId)
  desktopCollapsedChapters.value = next
}

function selectFromMobileNav(chapterId: string, elementId: string) {
  selectElement(chapterId, elementId)
  mobileNavOpen.value = false
}

function enrollFromPlayer() {
  if (!course.value || enrollment.value) return
  // Use the detail page's signed-document preparation and plugin pre-flight.
  router.push(`/courses/${course.value.id}`)
}

async function markInProgress() {
  if (!enrollment.value || !activeElement.value) return
  const current = progress.value[activeElement.value]
  if (current?.status === 'completed' || current?.status === 'in_progress' || current?.status === 'submitted') return
  try {
    const req: UpdateProgressRequest = {
      element_id: activeElement.value,
      status: 'in_progress',
      score: current?.score ?? null,
    }
    const stored = await invoke<ElementProgress>('update_progress', { enrollmentId: enrollment.value.id, req })
    if (stored.enrollment_id === enrollment.value?.id) progress.value[stored.element_id] = stored
  } catch (e) {
    console.error('Failed to mark in progress:', e)
  }
}

async function markComplete(score?: number) {
  if (!enrollment.value || !activeElement.value) return
  const elementId = activeElement.value
  const enrollmentId = enrollment.value.id
  const elementType = currentElement.value?.element_type
  const wasCompleted = progress.value[elementId]?.status === 'completed'
  try {
    const req: UpdateProgressRequest = {
      element_id: elementId,
      status: 'completed',
      score: score ?? null,
    }
    await invoke('update_progress', {
      enrollmentId,
      req,
    })
    if (enrollment.value?.id !== enrollmentId) return
    if (!wasCompleted) void haptics.lessonCompleted()
    // Update local progress
    progress.value[elementId] = {
      ...progress.value[elementId],
      id: progress.value[elementId]?.id ?? '',
      enrollment_id: enrollmentId,
      element_id: elementId,
      status: 'completed',
      score: score ?? null,
      time_spent: 0,
      completed_at: new Date().toISOString(),
      updated_at: new Date().toISOString(),
    }
    // A newly-passed assessment may complete the course — refresh the
    // claim affordance.
    void refreshCompletionStatus()
    // Skills mint by default at the end of a course/tutorial: when this
    // completes the final element, auto-claim the completion credentials and
    // celebrate. Guarded so it fires at most once and never on a course that
    // was already complete when opened.
    if (
      totalElements.value > 0 &&
      completedElements.value === totalElements.value &&
      !autoMintFired.value &&
      !courseCompleted.value
    ) {
      void mintAndCelebrate()
      return
    }
    // Auto-advance to next element after a short delay — but skip for
    // element types where staying put is more useful (replay results,
    // try again, review the score) than jumping ahead.
    if (shouldAutoAdvance(elementType)) {
      setTimeout(() => {
        if (enrollment.value?.id === enrollmentId && activeElement.value === elementId) advanceToNext()
      }, 500)
    }
  } catch (e) {
    console.error('Failed to update progress:', e)
  }
}

function sanitizeFileName(name: string): string {
  const trimmed = name.trim()
  const safe = trimmed.replace(/[\\/:*?"<>|]/g, '-').replace(/\s+/g, ' ')
  return safe || 'download'
}

function inferMimeFromName(fileName: string | null | undefined): string | null {
  if (!fileName) return null
  const lower = fileName.toLowerCase()
  if (lower.endsWith('.pdf')) return 'application/pdf'
  if (lower.endsWith('.txt')) return 'text/plain'
  if (lower.endsWith('.zip')) return 'application/zip'
  if (lower.endsWith('.json')) return 'application/json'
  if (lower.endsWith('.csv')) return 'text/csv'
  return null
}

function extensionForMime(mime: string): string {
  if (mime === 'application/pdf') return 'pdf'
  if (mime === 'text/plain') return 'txt'
  if (mime === 'application/zip') return 'zip'
  if (mime === 'application/json') return 'json'
  if (mime === 'text/csv') return 'csv'
  return 'bin'
}

function buildDownloadFileName(rawName: string | null | undefined, mimeType: string): string {
  const base = sanitizeFileName(rawName || 'download')
  if (/\.[a-z0-9]+$/i.test(base)) return base
  return `${base}.${extensionForMime(mimeType)}`
}

async function onDownloadClick() {
  if (!currentElement.value) return
  const element = currentElement.value
  downloadError.value = null

  if (!element.content_cid) {
    downloadError.value = t('learn.player.noFileAttached')
    return
  }

  downloadingElementId.value = currentElement.value.id

  try {
    const bytes = await invoke<number[]>('content_resolve_bytes', {
      identifier: element.content_cid,
    })

    const mimeType = inferMimeFromName(element.title)
      ?? (element.element_type === 'pdf' ? 'application/pdf' : 'application/octet-stream')
    const fileName = buildDownloadFileName(element.title, mimeType)
    const blob = new Blob([new Uint8Array(bytes)], { type: mimeType })
    const objectUrl = URL.createObjectURL(blob)

    const anchor = document.createElement('a')
    anchor.href = objectUrl
    anchor.download = fileName
    document.body.appendChild(anchor)
    anchor.click()
    anchor.remove()
    setTimeout(() => URL.revokeObjectURL(objectUrl), 1500)

    await markComplete()
  } catch (e) {
    console.error('Failed to download content:', e)
    downloadError.value = t('learn.player.downloadFailed', { error: String(e) })
  } finally {
    downloadingElementId.value = null
  }
}

/** Element types that should NOT auto-advance on `markComplete`. Plugin
 *  elements are interactive (replay, retry, review results), so jumping
 *  forward on completion is almost always wrong. The learner clicks Next
 *  themselves. Future: plugin manifest can opt back into auto-advance.
 *  Package elements never auto-advance either: the package has its own
 *  navigation, and its completion arrives through `onRecordedProgress`. */
function shouldAutoAdvance(elementType: string | undefined): boolean {
  if (!elementType) return true
  const NO_AUTO_ADVANCE: ReadonlyArray<string> = ['plugin', 'package']
  return !NO_AUTO_ADVANCE.includes(elementType)
}

function advanceToNext() {
  if (!activeChapter.value || !activeElement.value) return
  const chElems = elements.value[activeChapter.value]
  if (!chElems) return
  const idx = chElems.findIndex(e => e.id === activeElement.value)
  if (idx >= 0 && idx < chElems.length - 1) {
    const nextEl = chElems[idx + 1]
    if (nextEl) {
      activeElement.value = nextEl.id
      return
    }
  }
  const chIdx = chapters.value.findIndex(c => c.id === activeChapter.value)
  if (chIdx >= 0 && chIdx < chapters.value.length - 1) {
    const nextCh = chapters.value[chIdx + 1]
    if (!nextCh) return
    const nextElems = elements.value[nextCh.id]
    if (nextElems && nextElems.length > 0) {
      activeChapter.value = nextCh.id
      activeElement.value = nextElems[0]!.id
    }
  }
}

function goToNext() {
  if (!hasNextElement.value) return
  advanceToNext()
}

function goToPrev() {
  if (!activeChapter.value || !activeElement.value) return
  const chElems = elements.value[activeChapter.value]
  if (!chElems) return
  const idx = chElems.findIndex(e => e.id === activeElement.value)
  if (idx > 0) {
    activeElement.value = chElems[idx - 1]!.id
    return
  }
  // Go to last element of previous chapter
  const chIdx = chapters.value.findIndex(c => c.id === activeChapter.value)
  if (chIdx > 0) {
    const prevCh = chapters.value[chIdx - 1]
    if (!prevCh) return
    const prevElems = elements.value[prevCh.id]
    if (prevElems && prevElems.length > 0) {
      activeChapter.value = prevCh.id
      activeElement.value = prevElems[prevElems.length - 1]!.id
    }
  }
}

function onGlobalKeydown(event: KeyboardEvent) {
  if (event.defaultPrevented) return
  if (event.key === 'Escape' && showTabs.value) {
    showTabs.value = false
    return
  }
  const target = event.target as HTMLElement | null
  const tag = target?.tagName?.toLowerCase()
  if (tag === 'input' || tag === 'textarea' || target?.isContentEditable) return
  if (event.key === 'Escape') {
    if (footerMenuOpen.value) {
      footerMenuOpen.value = false
      return
    }
    if (notesOpen.value) {
      notesOpen.value = false
      return
    }
    if (mobileNavOpen.value) {
      mobileNavOpen.value = false
      return
    }
  }
  if (event.key === 'ArrowRight') {
    goToNext()
  }
  if (event.key === 'ArrowLeft') {
    goToPrev()
  }
}

function elementStatus(elementId: string): string {
  return progress.value[elementId]?.status ?? 'not_started'
}

function elementTypeIcon(elementType: string): string {
  switch (elementType) {
    case 'video': return 'M14.752 11.168l-3.197-2.132A1 1 0 0010 9.87v4.263a1 1 0 001.555.832l3.197-2.132a1 1 0 000-1.664z'
    case 'text': return 'M4 6h16M4 12h16M4 18h7'
    case 'pdf': return 'M7 21h10a2 2 0 002-2V9.414a1 1 0 00-.293-.707l-5.414-5.414A1 1 0 0012.586 3H7a2 2 0 00-2 2v14a2 2 0 002 2z'
    case 'downloadable': return 'M4 16v1a3 3 0 003 3h10a3 3 0 003-3v-1m-4-4l-4 4m0 0l-4-4m4 4V4'
    case 'quiz': case 'assessment': return 'M9 5H7a2 2 0 00-2 2v12a2 2 0 002 2h10a2 2 0 002-2V7a2 2 0 00-2-2h-2M9 5a2 2 0 002 2h2a2 2 0 002-2M9 5a2 2 0 012-2h2a2 2 0 012 2'
    case 'objective_single_mcq': case 'objective_multi_mcq': case 'subjective_mcq': return 'M9 12l2 2 4-4m6 2a9 9 0 11-18 0 9 9 0 0118 0z'
    case 'essay': return 'M11 5H6a2 2 0 00-2 2v11a2 2 0 002 2h11a2 2 0 002-2v-5m-1.414-9.414a2 2 0 112.828 2.828L11.828 15H9v-2.828l8.586-8.586z'
    case 'interactive': return 'M13 10V3L4 14h7v7l9-11h-7z'
    default: return 'M7 21h10a2 2 0 002-2V9.414a1 1 0 00-.293-.707l-5.414-5.414A1 1 0 0012.586 3H7a2 2 0 00-2 2v14a2 2 0 002 2z'
  }
}

function elementTypeLabel(elementType: string): string {
  switch (elementType) {
    case 'video': return t('learn.player.elementType.video')
    case 'text': return t('learn.player.elementType.text')
    case 'pdf': return t('learn.player.elementType.pdf')
    case 'downloadable': return t('learn.player.elementType.downloadable')
    case 'quiz': return t('learn.player.elementType.quiz')
    case 'assessment': return t('learn.player.elementType.assessment')
    case 'objective_single_mcq': return t('learn.player.elementType.singleChoice')
    case 'objective_multi_mcq': return t('learn.player.elementType.multipleChoice')
    case 'subjective_mcq': return t('learn.player.elementType.subjective')
    case 'essay': return t('learn.player.elementType.essay')
    case 'interactive': return t('learn.player.elementType.interactive')
    case 'package': return t('learn.player.elementType.package')
    default: return t('learn.player.elementType.content')
  }
}

// The package label names the course's publisher; a package file the learner
// opened on this device has none.
const coursePublisher = computed(() => {
  const value = course.value
  if (!value || value.provenance === 'package_file') return null
  return value.author_name || value.author_address || null
})

// A package element's progress comes from the host, which rolled up the
// package's own report. Never auto-advances; completing the last element
// finishes the course the same way any other element does.
function onRecordedProgress(next: ElementProgress) {
  if (!enrollment.value || next.enrollment_id !== enrollment.value.id) return
  const wasComplete = progress.value[next.element_id]?.status === 'completed'
  progress.value[next.element_id] = next
  if (wasComplete || next.status !== 'completed') return
  void refreshCompletionStatus()
  if (
    totalElements.value > 0 &&
    completedElements.value === totalElements.value &&
    !autoMintFired.value &&
    !courseCompleted.value
  ) {
    void mintAndCelebrate()
  }
}

// Element dispatch — see alexandria/src/components/course/elementRegistry.ts
const elementBinding = computed(() =>
  currentElement.value ? resolveElementBinding(currentElement.value.element_type) : null,
)

const elementHostContext = computed<ElementHostContext | null>(() => {
  const el = currentElement.value
  if (!el) return null
  return {
    courseId,
    element: el,
    isCompleted: elementStatus(el.id) === 'completed',
    downloading: downloadingElementId.value === el.id,
    downloadError: downloadError.value,
    enrollmentId: enrollment.value?.id ?? null,
    integritySessionId: sentinelStarted.value ? sentinel.getSessionId() : null,
    readOnly: courseCompleted.value,
    videoInitialTimestamp: videoInitialTimestamp.value,
    videoSeekRequest: videoSeekRequest.value,
    lessonNotes: lessonNotes.value,
    canTakeNotes: canUseNotes.value,
    onTextReady: () => {
      if (el.id === activeElement.value) {
        loadedText.value = el.id
        void nextTick(scanSubscreenHeadings)
      }
    },
    onDownload: onDownloadClick,
    onComplete: () => { void markComplete() },
    onScoredComplete: (score: number) => { void markComplete(score) },
    onQuizComplete: (result: QuizResult) => { void markComplete(result.score) },
    onVideoTimeUpdate,
    onVideoAddNote,
    onRecordedProgress,
    progress: progress.value[el.id] ?? null,
    publisher: coursePublisher.value,
    elementTypeLabel,
  }
})

</script>

<template>
  <div class="flex-1 min-h-0 flex flex-col">
    <!-- Loading skeleton -->
    <div v-if="loading" class="flex-1 min-h-0 flex gap-0">
      <!-- Sidebar skeleton — hidden below lg (phones and narrow windows) -->
      <div class="hidden lg:block w-72 shrink-0 border-e border-border p-4 space-y-4">
        <div class="h-4 w-24 animate-pulse rounded bg-muted/40" />
        <div class="space-y-1">
          <div class="h-5 w-48 animate-pulse rounded bg-muted/40" />
          <div class="h-1.5 w-full animate-pulse rounded-full bg-muted/30" />
        </div>
        <div class="space-y-3 pt-2">
          <div v-for="i in 3" :key="i" class="space-y-1">
            <div class="h-3 w-20 animate-pulse rounded bg-muted/30" />
            <div v-for="j in 3" :key="j" class="flex items-center gap-2 px-2 py-1.5">
              <div class="h-5 w-5 animate-pulse rounded-full bg-muted/30" />
              <div class="h-3.5 flex-1 animate-pulse rounded bg-muted/30" />
            </div>
          </div>
        </div>
      </div>
      <!-- Content skeleton -->
      <div class="flex-1 p-4 md:p-6">
        <div class="max-w-3xl mx-auto space-y-4">
          <div class="flex items-center gap-2">
            <div class="h-5 w-16 animate-pulse rounded-full bg-muted/30" />
            <div class="h-5 w-12 animate-pulse rounded bg-muted/30" />
          </div>
          <div class="h-7 w-64 max-w-full animate-pulse rounded bg-muted/40" />
          <div class="h-[400px] animate-pulse rounded-lg bg-muted/20" />
        </div>
      </div>
    </div>

    <!-- Course not found -->
    <div v-else-if="!course" class="flex items-center justify-center flex-1 min-h-0 px-4">
      <div class="text-center">
        <div class="mx-auto mb-4 flex h-16 w-16 items-center justify-center rounded-full bg-muted/30">
          <svg class="h-8 w-8 text-muted-foreground/50" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.5">
            <path stroke-linecap="round" stroke-linejoin="round" d="M12 6.253v13m0-13C10.832 5.477 9.246 5 7.5 5S4.168 5.477 3 6.253v13C4.168 18.477 5.754 18 7.5 18s3.332.477 4.5 1.253m0-13C13.168 5.477 14.754 5 16.5 5c1.747 0 3.332.477 4.5 1.253v13C19.832 18.477 18.247 18 16.5 18c-1.746 0-3.332.477-4.5 1.253" />
          </svg>
        </div>
        <h2 class="text-lg font-semibold text-foreground">{{ $t('learn.player.notFoundTitle') }}</h2>
        <p class="mt-1 text-sm text-muted-foreground">{{ $t('learn.player.notFoundBody') }}</p>
        <AppButton variant="secondary" size="sm" class="mt-4" @click="router.push('/courses')">
          {{ $t('learn.player.browseCourses') }}
        </AppButton>
      </div>
    </div>

    <!-- Main Player Layout -->
    <div v-else class="flex flex-col lg:flex-row gap-0 flex-1 min-h-0" :class="{ 'reading-frame': readingActive }" :style="readingInsets">
      <!-- Reading mode's progress rail: course progress, and the way to bring the bars back. -->
      <button
        v-if="readingActive"
        type="button"
        data-reading-rail
        class="reading-rail"
        :tabindex="chromeHidden ? 0 : -1"
        :aria-label="t('learn.player.showControls')"
        @click="reading.reveal()"
      >
        <span
          class="progress-fill block h-full"
          :class="progressPercent === 100 ? 'bg-emerald-500' : 'bg-primary'"
          :style="{ width: `${progressPercent}%` }"
          aria-hidden="true"
        />
      </button>
      <!-- ======================================= -->
      <!-- NARROW: Compact chapter/element header (below lg, so a narrow desktop window does not squeeze the lesson between two sidebars) -->
      <!-- ======================================= -->
      <div
        v-if="phone || !isTutorial"
        ref="playerHeader"
        data-player-header
        class="lg:hidden shrink-0 border-b border-border bg-card/70 backdrop-blur"
        :class="readingActive && ['reading-bar', 'reading-bar-top', { 'reading-bar-hidden': chromeHidden }]"
      >
        <div class="flex min-h-[55px] items-center gap-0 px-1 md:gap-2 md:px-3 md:min-h-0 md:py-2">
          <button
            aria-haspopup="dialog" :aria-expanded="mobileNavOpen"
            class="flex min-h-11 min-w-0 flex-1 items-center gap-2 md:min-h-0 rounded-lg px-2 py-1 text-start active:bg-muted"
            :aria-label="phone && currentElement ? `${$t('learn.player.openChapterNav')}, ${currentElement.title}` : $t('learn.player.openChapterNav')"
            @click="openMobileNav"
          >
            <svg class="h-5 w-5 shrink-0 text-muted-foreground" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
              <path stroke-linecap="round" stroke-linejoin="round" d="M4 6h16M4 12h16M4 18h16" />
            </svg>
            <span class="min-w-0 flex-1">
              <span class="hidden truncate text-[10px] md:block uppercase tracking-wide text-muted-foreground">{{ currentChapter?.title }}</span>
              <span class="block truncate text-xs font-medium text-foreground">{{ currentElement?.title }}</span>
            </span>
          </button>

          <button
            class="grid size-11 shrink-0 place-items-center rounded-md text-muted-foreground active:bg-muted md:size-auto md:p-1"
            :aria-label="$t('learn.player.backToCourse')"
            @click="router.push({ path: `/courses/${courseId}`, query: isTutorial ? { overview: '1' } : undefined })"
          >
            <svg class="h-4 w-4 max-md:rtl:rotate-180" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
              <path stroke-linecap="round" stroke-linejoin="round" d="M15 19l-7-7 7-7" />
            </svg>
          </button>

          <span class="shrink-0 text-xs md:text-[10px] text-muted-foreground" role="progressbar" :aria-label="$t('learn.player.courseProgress')" :aria-valuenow="progressPercent">
            {{ completedElements }}/{{ totalElements }}
          </span>
          <ReaderFocusControls
            :is-text-lesson="currentElement?.element_type === 'text'"
            :is-assessment="isAssessment"
            compact
          />
          <button v-if="tabsAllowed" class="grid size-11 shrink-0 place-items-center rounded-lg active:bg-muted"
            :class="{ 'bg-primary/15 text-primary-text': showTabs }"
            :aria-label="$t('settings.navigation.mobileTitle')" :aria-expanded="showTabs"
            data-testid="player-toggle-tabs" @click="showTabs = !showTabs">
            <svg class="size-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true">
              <rect v-for="(pos, i) in [[3,3],[14,3],[3,14],[14,14]]" :key="i" :x="pos[0]" :y="pos[1]" width="7" height="7" rx="1.5"/>
            </svg>
          </button>
        </div>
        <div class="hidden h-0.5 bg-muted/40 md:block">
          <div
            class="progress-fill h-full"
            :class="progressPercent === 100 ? 'bg-emerald-500' : 'bg-primary'"
            :style="{ width: `${progressPercent}%` }"
          />
        </div>
      </div>

      <div
        v-if="!isTutorial && !focusModeActive"
        v-show="sidebarOpen && !notesOpen"
        :id="chapterPanelId"
        data-player-sidebar
        class="hidden lg:block w-80 shrink-0 overflow-y-auto border-e border-border bg-card/30"
        :class="{ 'focus-dimmed': dimDistractions }"
      >
        <div class="p-4 space-y-4">
          <div class="flex items-center justify-between gap-2">
            <button
              class="flex items-center gap-1.5 text-xs text-muted-foreground transition-colors hover:text-foreground"
              @click="router.push(`/courses/${courseId}`)"
            >
              <svg class="h-3.5 w-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                <path stroke-linecap="round" stroke-linejoin="round" d="M15 19l-7-7 7-7" />
              </svg>
              {{ $t('learn.player.backToCourse') }}
            </button>
            <button
              v-if="currentElement"
              ref="closeChapterNav"
              type="button"
              class="grid size-9 shrink-0 place-items-center rounded-lg hover:bg-muted"
              :aria-label="$t('learn.player.closeChapterNav')"
              :aria-controls="chapterPanelId"
              :aria-expanded="sidebarOpen"
              @click="setChapterNavOpen(false)"
            >
              <svg class="size-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true">
                <path stroke-linecap="round" d="M4 6h16M4 12h16M4 18h16" />
              </svg>
            </button>
          </div>

          <!-- Course title + progress -->
          <div class="space-y-2">
            <div class="flex items-start justify-between gap-2">
              <h2 class="text-sm font-semibold text-foreground leading-snug">{{ course.title }}</h2>
              <ProvenanceBadge :provenance="course.provenance" />
            </div>
            <div class="space-y-1">
              <div class="flex items-center justify-between text-xs text-muted-foreground">
                <span>{{ $t('learn.player.completeOfTotal', { done: completedElements, total: totalElements }) }}</span>
                <span class="font-medium">{{ progressPercent }}%</span>
              </div>
              <div class="h-1.5 overflow-hidden rounded-full bg-muted/30">
                <div
                  class="progress-fill h-full rounded-full"
                  :class="progressPercent === 100 ? 'bg-emerald-500' : 'bg-primary'"
                  :style="{ width: `${progressPercent}%` }"
                />
              </div>
            </div>

            <!-- Claim credential — visible once the assessed elements pass -->
            <div v-if="completionStatus?.ready" class="rounded-lg border border-emerald-500/30 bg-emerald-500/10 p-3">
              <p class="text-xs font-medium text-emerald-700 dark:text-emerald-300">
                {{ $t('learn.player.claimReadyTitle') }}
              </p>
              <button
                :disabled="claiming"
                class="mt-2 w-full rounded-md bg-emerald-600 px-3 py-1.5 text-xs font-medium text-white transition-colors hover:bg-emerald-700 disabled:opacity-60"
                @click="mintAndCelebrate"
              >
                {{ claiming ? $t('learn.player.claiming') : $t('learn.player.claimCredential') }}
              </button>
              <p v-if="claimError" class="mt-2 text-xs text-error">{{ claimError }}</p>
              <div v-if="claimTxHash && completionReceipt?.witness_status === 'confirmed'" class="mt-2 text-xs text-emerald-700 dark:text-emerald-300">
                <p>{{ $t('learn.player.publicRecordSaved') }}</p>
                <details class="mt-1">
                  <summary class="cursor-pointer">{{ $t('common.advanced.toggle') }}</summary>
                  <span class="mt-1 block break-all font-mono">{{ claimTxHash.slice(0, 16) }}…</span>
                </details>
              </div>
            </div>
            <div
              v-else-if="completionStatus && completionStatus.required_count > 0"
              class="text-xs text-muted-foreground"
            >
              {{ $t('learn.player.assessmentsPassed', { passed: completionStatus.required_count - completionStatus.missing_elements.length, total: completionStatus.required_count }) }}
            </div>
            <!-- Content-only / already-finished course: no gradeable gate, so
                 offer the completion credential once everything is consumed.
                 Re-claiming is idempotent, so this also re-mints for a course
                 finished before credentials existed. -->
            <p
              v-else-if="isPackageOnlyCourse && (progressPercent === 100 || courseCompleted)"
              class="rounded-lg border border-border bg-muted/30 p-3 text-xs text-muted-foreground"
            >
              {{ $t('learn.package.courseComplete') }}
            </p>
            <div
              v-else-if="progressPercent === 100 || courseCompleted"
              class="rounded-lg border border-emerald-500/30 bg-emerald-500/10 p-3"
            >
              <p class="text-xs font-medium text-emerald-700 dark:text-emerald-300">
                {{ $t('learn.player.getCredentialTitle') }}
              </p>
              <button
                :disabled="claiming"
                class="mt-2 w-full rounded-md bg-emerald-600 px-3 py-1.5 text-xs font-medium text-white transition-colors hover:bg-emerald-700 disabled:opacity-60"
                @click="finishCourse"
              >
                {{ claiming ? $t('learn.player.creatingCredential') : $t('learn.player.getCompletionCredential') }}
              </button>
              <p v-if="claimError" class="mt-2 text-xs text-error">{{ claimError }}</p>
            </div>
          </div>

          <!-- Sentinel integrity monitoring (assessments only) -->
          <div
            v-if="sentinelStarted"
            class="space-y-2.5 rounded-lg border border-border/60 bg-card/60 p-3"
          >
            <div class="flex items-center gap-2">
              <span class="relative flex h-2 w-2">
                <span
                  class="absolute inline-flex h-full w-full animate-ping rounded-full opacity-75"
                  :class="sentinel.integrityScore.value > 0.7 ? 'bg-emerald-500' : sentinel.integrityScore.value > 0.4 ? 'bg-amber-400' : 'bg-red-500'"
                />
                <span
                  class="relative inline-flex h-2 w-2 rounded-full"
                  :class="sentinel.integrityScore.value > 0.7 ? 'bg-emerald-500' : sentinel.integrityScore.value > 0.4 ? 'bg-amber-400' : 'bg-red-500'"
                />
              </span>
              <span class="text-xs font-medium text-foreground">{{ $t('learn.player.integrityMonitoring') }}</span>
              <InfoTip :label="$t('learn.player.whyMonitoringLabel')" placement="bottom" class="ms-auto">
                <span class="mb-1 block font-semibold text-foreground">{{ $t('learn.player.whyMonitoringTitle') }}</span>
                {{ $t('learn.player.whyMonitoringBody') }}
                <span class="mt-2 mb-1 block font-semibold text-foreground">{{ $t('learn.player.privacyTitle') }}</span>
                {{ $t('learn.player.privacyBody') }}
              </InfoTip>
            </div>

            <div class="flex items-center justify-between text-xs">
              <span class="text-muted-foreground">{{ $t('learn.player.integrityScore') }}</span>
              <span
                class="font-semibold"
                :class="sentinel.integrityScore.value > 0.7 ? 'text-emerald-600 dark:text-emerald-400' : sentinel.integrityScore.value > 0.4 ? 'text-amber-600 dark:text-amber-400' : 'text-error'"
              >
                {{ Math.round(sentinel.integrityScore.value * 100) }}%
              </span>
            </div>

            <!-- Optional camera presence check -->
            <div class="flex items-center justify-between gap-2 border-t border-border/50 pt-2">
              <span class="inline-flex items-center gap-1.5 text-xs text-muted-foreground">
                <template v-if="cameraStream">
                  <span
                    class="h-1.5 w-1.5 rounded-full"
                    :class="lastFacePresent ? 'bg-emerald-500' : 'bg-muted-foreground/50'"
                  />
                  {{ lastFacePresent === null ? $t('learn.player.cameraConnecting') : lastFacePresent ? $t('learn.player.faceVerified') : $t('learn.player.noFaceDetected') }}
                </template>
                <template v-else>{{ $t('learn.player.cameraOff') }}</template>
              </span>
              <button
                class="rounded-md px-2 py-1 text-[11px] font-medium transition-colors disabled:opacity-60"
                :class="cameraStream
                  ? 'text-muted-foreground hover:text-foreground'
                  : 'bg-primary/10 text-primary-text hover:bg-primary/15'"
                :disabled="cameraStarting"
                @click="cameraStream ? disableCamera() : enableCamera()"
              >
                {{ cameraStarting ? $t('learn.player.cameraStarting') : cameraStream ? $t('learn.player.cameraTurnOff') : $t('learn.player.cameraEnable') }}
              </button>
            </div>
            <p v-if="cameraError" class="text-[11px] text-error">{{ cameraError }}</p>
            <!-- Camera off (declined or not enabled): behavioral monitoring still
                 runs, but without presence verification the credential earned here
                 carries lower assurance. Tell the learner so the choice is informed. -->
            <p v-if="!cameraStream" class="text-[11px] text-amber-600 dark:text-amber-400">
              {{ $t('learn.player.reducedConfidenceNoCamera') }}
            </p>

            <!-- Video drives on-device face detection. Rendered off-screen
                 (fixed, far off-viewport) rather than display:none — WKWebView
                 does not paint frames from a display:none video, so a hidden
                 one yields blank frames and "no face detected". -->
            <video
              ref="cameraVideoRef"
              class="pointer-events-none fixed -start-[10000px] top-0 h-[240px] w-[320px] opacity-0"
              playsinline
              autoplay
              muted
              width="320"
              height="240"
            />
          </div>
        </div>

        <!-- Chapter list -->
        <div class="px-2.5 pb-4 space-y-2.5">
          <div
            v-for="(ch, chIndex) in chapters"
            :key="ch.id"
            class="rounded-xl border overflow-hidden transition-colors duration-(--duration-fast)"
            :class="activeChapter === ch.id
              ? 'border-primary/35 bg-primary/[0.03]'
              : 'border-border/60 bg-muted/15'"
          >
            <!-- Collapsible Chapter Header Band -->
            <button
              type="button"
              class="flex w-full items-center gap-2 px-2.5 py-2 text-start transition-colors duration-(--duration-fast)"
              :class="activeChapter === ch.id
                ? 'bg-primary/[0.07] hover:bg-primary/[0.11]'
                : 'bg-muted/35 hover:bg-muted/55'"
              :aria-expanded="!desktopCollapsedChapters.has(ch.id)"
              @click="toggleDesktopChapter(ch.id)"
            >
              <span
                class="flex h-5 w-5 shrink-0 items-center justify-center rounded-md text-[10px] font-bold"
                :class="isChapterComplete(ch.id)
                  ? 'bg-emerald-100 text-emerald-700 dark:bg-emerald-900/40 dark:text-emerald-400'
                  : activeChapter === ch.id
                    ? 'bg-primary/15 text-primary'
                    : 'bg-background/80 text-muted-foreground border border-border/60'"
              >
                <svg v-if="isChapterComplete(ch.id)" class="h-3 w-3" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2.5" aria-hidden="true">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M5 13l4 4L19 7" />
                </svg>
                <template v-else>{{ chIndex + 1 }}</template>
              </span>
              <span class="min-w-0 flex-1 truncate text-xs font-semibold text-foreground">
                {{ ch.title }}
              </span>
              <span class="shrink-0 text-[10px] font-medium tabular-nums text-muted-foreground">
                {{ chapterCompletedCount(ch.id) }}/{{ (elements[ch.id] ?? []).length }}
              </span>
              <svg
                class="h-3.5 w-3.5 shrink-0 text-muted-foreground transition-transform duration-(--duration-fast)"
                :class="desktopCollapsedChapters.has(ch.id) ? '-rotate-90' : ''"
                fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2"
                aria-hidden="true"
              >
                <path stroke-linecap="round" stroke-linejoin="round" d="M19 9l-7 7-7-7" />
              </svg>
            </button>

            <!-- Indented Element (lesson) buttons with vertical hierarchy rail -->
            <div
              v-show="!desktopCollapsedChapters.has(ch.id)"
              class="border-t border-border/45 py-1.5 pe-1.5 ps-2.5"
            >
              <div class="ms-2 border-s border-border/65 ps-2 space-y-0.5">
                <button
                  v-for="el in elements[ch.id] ?? []"
                  :key="el.id"
                  class="pressable group flex w-full items-center gap-2 rounded-lg px-2 py-1.5 text-start md:hover:-translate-y-px md:hover:shadow-sm *:pointer-events-none"
                  :class="activeElement === el.id
                    ? 'bg-primary/12 shadow-sm ring-1 ring-primary/25'
                    : 'hover:bg-muted/50'"
                  @click="selectElement(ch.id, el.id)"
                >
                  <!-- Status/type indicator -->
                  <span
                    class="flex h-4 w-4 items-center justify-center rounded-full border flex-shrink-0"
                    :class="elementStatus(el.id) === 'completed'
                      ? 'border-emerald-500 bg-emerald-500 text-white'
                      : activeElement === el.id
                        ? 'border-primary bg-primary/10 text-primary'
                        : elementStatus(el.id) === 'in_progress'
                          ? 'border-amber-400 bg-amber-400/10 text-amber-400'
                          : 'border-border/80 text-muted-foreground'"
                  >
                    <svg v-if="elementStatus(el.id) === 'completed'" class="h-2.5 w-2.5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="3" aria-hidden="true">
                      <path stroke-linecap="round" stroke-linejoin="round" d="M5 13l4 4L19 7" />
                    </svg>
                    <svg v-else class="h-2.5 w-2.5" :class="activeElement === el.id ? '' : 'opacity-65'" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true">
                      <path stroke-linecap="round" stroke-linejoin="round" :d="elementTypeIcon(el.element_type)" />
                    </svg>
                  </span>
                  <span class="min-w-0 flex-1">
                    <span
                      class="block truncate text-[12.5px] leading-tight"
                      :class="activeElement === el.id
                        ? 'font-semibold text-primary'
                        : elementStatus(el.id) === 'completed'
                          ? 'font-normal text-foreground/70'
                          : 'font-medium text-foreground/90 group-hover:text-foreground'"
                    >
                      {{ el.title }}
                    </span>
                    <span class="mt-0.5 block truncate text-[10.5px] leading-tight text-muted-foreground/85">
                      {{ elementTypeLabel(el.element_type) }}<template v-if="el.duration_seconds"> · {{ $t('learn.player.minutes', { count: Math.max(1, Math.round(el.duration_seconds / 60)) }) }}</template>
                    </span>
                  </span>
                </button>
              </div>
            </div>
          </div>
        </div>
      </div>

      <!-- ============================== -->
      <!-- MAIN CONTENT AREA              -->
      <!-- ============================== -->
      <div class="flex-1 min-w-0 flex flex-col overflow-hidden" :class="{ 'reading-clip': readingActive }">
        <div v-if="monitoringError" role="alert" class="m-3 shrink-0 space-y-2 rounded-lg border border-error/40 bg-error/5 p-3 text-sm text-error">
          <p>{{ monitoringError }}</p>
          <AppButton variant="outline" :loading="monitoringPending" @click="monitoringRetry++">{{ $t('common.actions.retry') }}</AppButton>
        </div>
        <SentinelIntro v-if="sentinelStarted" class="m-3 shrink-0" />
        <div v-if="currentElement" :key="currentElement.id" ref="lessonBody" data-lesson-body class="lesson-body flex-1 min-h-0 flex flex-col bg-gradient-to-b from-muted/20 via-transparent to-transparent" :class="isFullBleedElement ? 'overflow-hidden' : 'overflow-y-auto md:overflow-hidden'">
            <!-- Element header. For full-bleed elements (plugins/video) it is
                 hidden on mobile — the compact top header already carries the
                 chapter/element/progress context, so the renderer gets the
                 whole viewport. For other elements on mobile it scrolls away
                 with the lesson (the lesson body is the scroller there). -->
            <div
              data-lesson-header
              class="shrink-0 z-10 border-b border-border/70 bg-background/90 px-4 md:px-6 py-3 backdrop-blur supports-[backdrop-filter]:bg-background/70"
              :class="{ 'hidden lg:block': isFullBleedElement }"
            >
              <!-- Breadcrumb -->
              <div v-if="!focusModeActive" class="hidden md:flex items-center gap-1.5 text-xs text-muted-foreground mb-3">
                <button
                  v-if="!isTutorial && !sidebarOpen"
                  ref="openChapterNav"
                  type="button"
                  class="hidden size-9 shrink-0 place-items-center rounded-lg hover:bg-muted lg:grid"
                  :aria-label="$t('learn.player.openChapterNav')"
                  :aria-controls="chapterPanelId"
                  :aria-expanded="sidebarOpen"
                  @click="setChapterNavOpen(true)"
                >
                  <svg class="size-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true">
                    <path stroke-linecap="round" d="M4 6h16M4 12h16M4 18h16" />
                  </svg>
                </button>
                <span>{{ currentChapter?.title }}</span>
                <svg class="h-3 w-3" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M9 5l7 7-7 7" />
                </svg>
                <span class="text-foreground">{{ currentElement.title }}</span>
              </div>
              <div v-else class="hidden md:flex items-center justify-between gap-2 mb-2">
                <span class="text-xs font-medium text-primary">{{ $t('learn.personalization.focusBanner') }}</span>
                <AppButton
                  type="button"
                  variant="ghost"
                  size="sm"
                  data-exit-focus-mode
                  @click="learningPrefs.setFocusMode(false)"
                >
                  {{ $t('learn.personalization.exitFocusMode') }}
                </AppButton>
              </div>

              <!-- Title row -->
              <div class="flex items-start justify-between gap-4">
                <div class="min-w-0">
                  <h1 class="hidden md:block text-xl md:text-2xl font-bold text-foreground leading-tight">{{ currentElement.title }}</h1>
                  <div class="md:mt-2 flex flex-wrap items-center gap-2">
                    <!-- Element type badge -->
                    <span class="inline-flex items-center gap-1.5 rounded-full px-2.5 py-0.5 text-xs font-medium"
                      :class="{
                        'bg-blue-100 text-blue-700 dark:bg-blue-900/30 dark:text-blue-400': currentElement.element_type === 'video' || isMcqType(currentElement.element_type),
                        'bg-gray-100 text-gray-700 dark:bg-gray-800 dark:text-gray-400': currentElement.element_type === 'text',
                        'bg-red-100 text-red-700 dark:bg-red-900/30 dark:text-red-400': currentElement.element_type === 'pdf',
                        'bg-green-100 text-green-700 dark:bg-green-900/30 dark:text-green-400': currentElement.element_type === 'downloadable',
                        'bg-amber-100 text-amber-700 dark:bg-amber-900/30 dark:text-amber-400': currentElement.element_type === 'quiz' || currentElement.element_type === 'assessment' || currentElement.element_type === 'interactive',
                        'bg-purple-100 text-purple-700 dark:bg-purple-900/30 dark:text-purple-400': currentElement.element_type === 'essay',
                      }"
                    >
                      <svg class="h-3 w-3" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                        <path stroke-linecap="round" stroke-linejoin="round" :d="elementTypeIcon(currentElement.element_type)" />
                      </svg>
                      {{ elementTypeLabel(currentElement.element_type) }}
                    </span>
                    <!-- Duration -->
                    <span v-if="currentElement.duration_seconds" class="text-xs text-muted-foreground">
                      {{ $t('learn.player.minutes', { count: Math.max(1, Math.round(currentElement.duration_seconds / 60)) }) }}
                    </span>
                    <!-- Monitored badge -->
                    <span v-if="isAssessment" class="inline-flex items-center gap-1 rounded-full bg-amber-100 px-2 py-0.5 text-[10px] font-medium text-amber-700 dark:bg-amber-900/30 dark:text-amber-400">
                      <svg class="h-3 w-3" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                        <path stroke-linecap="round" stroke-linejoin="round" d="M9 12.75L11.25 15 15 9.75m-3-7.036A11.959 11.959 0 013.598 6 11.99 11.99 0 003 9.749c0 5.592 3.824 10.29 9 11.623 5.176-1.332 9-6.03 9-11.622 0-1.31-.21-2.571-.598-3.751h-.152c-3.196 0-6.1-1.248-8.25-3.285z" />
                      </svg>
                      {{ $t('learn.player.monitored') }}
                    </span>
                  </div>
                </div>

                <!-- Status -->
                <div v-if="elementStatus(currentElement.id) === 'completed'" class="flex-shrink-0">
                  <span class="inline-flex items-center gap-1.5 rounded-full bg-emerald-100 px-2.5 py-1 text-xs font-medium text-emerald-700 dark:bg-emerald-900/30 dark:text-emerald-400">
                    <svg class="h-3.5 w-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                      <path stroke-linecap="round" stroke-linejoin="round" d="M5 13l4 4L19 7" />
                    </svg>
                    {{ $t('learn.player.completed') }}
                    <span v-if="progress[currentElement.id]?.score != null" class="ms-0.5">
                      {{ Math.round((progress[currentElement.id]!.score!) * 100) }}%
                    </span>
                    <span v-if="currentElement.element_type === 'package'" class="ms-0.5 font-normal">
                      · {{ $t('learn.package.selfReportedShort') }}
                    </span>
                  </span>
                </div>
                <span v-else-if="elementStatus(currentElement.id) === 'submitted'" class="text-xs font-medium text-muted-foreground">
                  {{ $t('learn.player.awaitingReview') }}
                </span>
                <div v-else-if="elementStatus(currentElement.id) === 'in_progress'" class="flex-shrink-0">
                  <span class="inline-flex items-center gap-1 rounded-full bg-amber-100 px-2.5 py-1 text-xs font-medium text-amber-700 dark:bg-amber-900/30 dark:text-amber-400">
                    {{ $t('learn.player.inProgress') }}
                  </span>
                </div>
              </div>

              <div v-if="!focusModeActive" class="hidden md:block mt-3">
                <div class="flex items-center justify-between text-[11px] text-muted-foreground mb-1">
                  <span>{{ $t('learn.player.courseProgress') }}</span>
                  <span>{{ completedElements }} / {{ totalElements }}</span>
                </div>
                <div class="h-1.5 overflow-hidden rounded-full bg-muted/40">
                  <div
                    class="progress-fill h-full rounded-full"
                    :class="progressPercent === 100 ? 'bg-success' : 'bg-primary'"
                    :style="{ width: `${progressPercent}%` }"
                  />
                </div>
              </div>

              <!-- Skill tags -->
              <div v-if="!focusModeActive && elementSkills.length > 0" class="mt-3 flex flex-wrap gap-1.5">
                <router-link
                  v-for="skill in elementSkills"
                  :key="skill.skill_id"
                  :to="`/skills/${skill.skill_id}`"
                  class="pressable inline-flex items-center rounded-full bg-primary/8 px-2 py-0.5 text-[10px] font-medium text-primary-text hover:bg-primary/15"
                >
                  {{ skill.skill_name }}
                </router-link>
              </div>
            </div>

            <!-- ============================== -->
            <!-- CONTENT RENDERERS              -->
            <!-- Dispatched via elementRegistry. Phase 0 of plugin system. -->
            <!-- ============================== -->
            <div
              ref="lessonContent"
              class="lesson-content flex"
              :style="learningPrefs.readerCssVars.value"
              :class="isVideoElement
                ? 'flex-1 min-h-0 overflow-hidden'
                : isFullBleedElement
                  ? 'flex-1 min-h-0 overflow-y-auto'
                  : ['flex-none md:flex-1 md:min-h-0 md:overflow-y-auto px-4 md:px-6 py-4 md:py-6 md:pb-6', { 'pb-20': !currentElement.sources?.length }]"
            >
              <component
                :is="elementBinding!.component"
                v-if="elementBinding && elementHostContext"
                :key="`${currentElement.element_type}-${activeChapter}-${activeElement}`"
                class="flex-1 min-h-0 min-w-0"
                v-bind="elementBinding.props(elementHostContext)"
                v-on="elementBinding.events(elementHostContext)"
              />
            </div>
            <LessonCredits v-if="currentElement.sources?.length && !focusModeActive" :sources="currentElement.sources" />
        </div>

        <!-- Empty state when no element selected -->
        <div v-else class="flex-1 flex items-center justify-center">
          <div class="text-center">
            <div class="mx-auto mb-4 flex h-16 w-16 items-center justify-center rounded-full bg-muted/30">
              <svg class="h-8 w-8 text-muted-foreground/50" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.5">
                <path stroke-linecap="round" stroke-linejoin="round" d="M4 6h16M4 12h16M4 18h7" />
              </svg>
            </div>
            <h3 class="text-sm font-medium text-foreground">{{ $t('learn.player.noElementTitle') }}</h3>
            <p class="mt-1 text-xs text-muted-foreground">{{ $t('learn.player.noElementBody') }}</p>
          </div>
        </div>

        <!-- ============================== -->
        <!-- NAVIGATION FOOTER              -->
        <!-- ============================== -->
        <div
          v-if="currentElement"
          ref="playerFooter"
          data-player-footer
          class="player-footer flex-shrink-0 border-t border-border bg-card/60 px-1 pt-[calc(0.125rem+min(var(--sab,env(safe-area-inset-bottom)),16px)*0.5)] pb-[calc(0.125rem+var(--sab,env(safe-area-inset-bottom)))] md:px-6 md:py-3 md:pb-[calc(0.75rem+var(--sab,0px))]"
          :class="readingActive && ['reading-bar', 'reading-bar-bottom', { 'reading-bar-hidden': chromeHidden }]"
        >
          <p v-if="claimError" class="mb-2 text-xs text-destructive">
            {{ $t('learn.player.finishError', { error: claimError }) }}
          </p>
          <p
            v-if="packageCourseComplete"
            data-package-course-complete
            role="status"
            class="mb-2 text-xs text-muted-foreground"
          >
            {{ $t('learn.package.courseComplete') }}
          </p>
          <div class="player-actions flex items-center justify-between gap-1 md:grid md:grid-cols-[minmax(0,1fr)_auto_minmax(0,1fr)] md:items-center md:gap-3">
            <!-- Left: Active Study Tools (Note, Tutor/Chat, Overflow Menu) -->
            <div class="flex min-w-0 items-center gap-1 md:col-start-1 md:row-start-1 md:justify-self-start md:gap-1.5">
              <button
                v-if="canUseNotes"
                type="button"
                data-testid="player-note-btn"
                class="inline-flex max-md:min-h-[44px] max-md:min-w-[44px] max-md:justify-center max-md:px-2 md:h-8 items-center gap-1.5 rounded-lg border border-border bg-muted/50 px-2.5 text-xs font-medium text-foreground transition-colors hover:bg-muted"
                :aria-label="t('notes.dock.take')"
                :title="t('notes.dock.take')"
                @click="openNotes"
              >
                <svg class="h-4 w-4 md:h-3.5 md:w-3.5 shrink-0 text-primary" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true">
                  <path stroke-linecap="round" stroke-linejoin="round" d="M16.862 4.487l1.687-1.688a1.875 1.875 0 112.652 2.652L10.582 16.07a4.5 4.5 0 01-1.897 1.13L6 18l.8-2.685a4.5 4.5 0 011.13-1.897l8.932-8.931z" />
                </svg>
                <span class="hidden md:inline">
                  {{ isVideoElement && videoDuration > 0 ? t('notes.dock.at', { time: formatNoteTime(videoTime) }) : t('notes.capture.label') }}
                </span>
                <span
                  v-if="lessonNotes.length > 0"
                  class="rounded-full bg-primary/15 px-1.5 py-0.5 text-[10px] font-semibold leading-none text-primary"
                >
                  {{ lessonNotes.length }}
                </span>
              </button>

              <AppButton
                v-if="phone && !chatRestricted"
                variant="secondary"
                size="sm"
                :aria-label="t('chat.panel.open')"
                :title="t('chat.panel.open')"
                @click="setChatOpen(true)"
              >
                <svg class="h-4 w-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" aria-hidden="true"><path d="M4 5h16v11H8l-4 4z" /></svg>
              </AppButton>
              <LearnerTutor
                v-if="course && enrollment && currentElement.element_type === 'text'"
                :key="currentElement.id"
                :course-id="courseId"
                :element-id="currentElement.id"
                in-footer
              />

              <div class="hidden shrink-0 lg:block">
                <ReaderFocusControls
                  compact
                  :is-text-lesson="currentElement?.element_type === 'text'"
                  :is-assessment="isAssessment"
                />
              </div>

              <!-- Overflow menu: Feedback, Full Notebook, Manual completion fallback -->
              <div v-if="!isAssessment && !sentinelStarted" ref="footerMenuRef" class="relative">
                <button
                  type="button"
                  data-testid="player-overflow-btn"
                  class="inline-flex max-md:min-h-[44px] max-md:min-w-[44px] md:h-8 md:w-8 items-center justify-center rounded-lg border border-transparent text-muted-foreground transition-colors hover:border-border hover:bg-muted/60 hover:text-foreground"
                  :aria-expanded="footerMenuOpen"
                  :aria-label="t('learn.player.moreActions')"
                  :title="t('learn.player.moreActions')"
                  @click.stop="footerMenuOpen = !footerMenuOpen"
                >
                  <svg class="h-4 w-4" fill="currentColor" viewBox="0 0 24 24" aria-hidden="true">
                    <circle cx="5" cy="12" r="1.75" />
                    <circle cx="12" cy="12" r="1.75" />
                    <circle cx="19" cy="12" r="1.75" />
                  </svg>
                </button>

                <div
                  v-if="footerMenuOpen"
                  class="absolute bottom-full start-0 mb-2 w-56 rounded-xl border border-border bg-card p-1.5 shadow-xl z-40"
                >
                  <router-link
                    v-if="currentElement"
                    :to="{ name: 'learner-notebook', query: { course: courseId, element: currentElement.id } }"
                    class="flex w-full items-center gap-2 rounded-lg px-2.5 py-2 text-xs font-medium text-foreground transition-colors hover:bg-muted"
                    @click="footerMenuOpen = false"
                  >
                    <svg class="h-4 w-4 text-muted-foreground" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.8" aria-hidden="true">
                      <path stroke-linecap="round" stroke-linejoin="round" d="M12 6.042A8.967 8.967 0 006 3.75c-1.052 0-2.062.18-3 .512v14.25A8.987 8.987 0 016 18c2.305 0 4.408.867 6 2.292m0-14.25a8.966 8.966 0 016-2.292c1.052 0 2.062.18 3 .512v14.25A8.987 8.987 0 0018 18a8.967 8.967 0 00-6 2.292m0-14.25v14.25" />
                    </svg>
                    {{ t('learn.notebook.openLesson') }}
                  </router-link>

                  <button
                    v-if="enrollment"
                    type="button"
                    class="flex w-full items-center gap-2 rounded-lg px-2.5 py-2 text-start text-xs font-medium text-foreground transition-colors hover:bg-muted"
                    @click="footerMenuOpen = false; openFeedback()"
                  >
                    <svg class="h-4 w-4 text-muted-foreground" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.8" aria-hidden="true">
                      <path stroke-linecap="round" stroke-linejoin="round" d="M7.5 8.25h9m-9 3H12m-9.75 1.51c0 1.6 1.123 2.994 2.707 3.227 1.087.16 2.185.283 3.293.369V21l4.076-4.076a1.526 1.526 0 0 1 1.037-.443 48.282 48.282 0 0 0 5.68-.494c1.584-.233 2.707-1.626 2.707-3.228V6.741c0-1.602-1.123-2.995-2.707-3.228A48.394 48.394 0 0 0 12 3c-2.392 0-4.744.175-7.043.513C3.373 3.746 2.25 5.14 2.25 6.741v6.018Z" />
                    </svg>
                    {{ t('learn.player.feedback') }}
                  </button>

                  <button
                    v-if="!chatRestricted && courseNotesList.length > 0"
                    type="button"
                    class="flex w-full items-center gap-2 rounded-lg px-2.5 py-2 text-start text-xs font-medium text-foreground transition-colors hover:bg-muted"
                    @click="footerMenuOpen = false; void chat.attachNotebook(courseId)"
                  >
                    <svg class="h-4 w-4 text-muted-foreground" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.8" aria-hidden="true">
                      <path stroke-linecap="round" stroke-linejoin="round" d="M9.813 15.904L9 18.75l-.813-2.846a4.5 4.5 0 00-3.09-3.09L2.25 12l2.846-.813a4.5 4.5 0 003.09-3.09L9 5.25l.813 2.846a4.5 4.5 0 003.09 3.09L15.75 12l-2.846.813a4.5 4.5 0 00-3.09 3.09z" />
                    </svg>
                    {{ t('notes.chat.attachCourse') }}
                  </button>

                  <button
                    v-if="enrollment && isContentElement && !showsInlineMarkComplete && elementStatus(currentElement.id) !== 'completed'"
                    type="button"
                    class="flex w-full items-center gap-2 rounded-lg px-2.5 py-2 text-start text-xs font-medium text-emerald-600 dark:text-emerald-400 transition-colors hover:bg-muted"
                    @click="footerMenuOpen = false; void markComplete()"
                  >
                    <svg class="h-4 w-4" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true">
                      <path stroke-linecap="round" stroke-linejoin="round" d="M5 13l4 4L19 7" />
                    </svg>
                    {{ t('learn.player.markComplete') }}
                  </button>
                </div>
              </div>
            </div>

            <!-- Mobile right cluster; unwraps into Desktop Grid Center (Prev/Next) & Right (Completion) -->
            <div class="flex shrink-0 items-center gap-1 md:contents">
              <!-- Desktop Right (col 3): Quiet Completion Action -->
              <div class="flex shrink-0 items-center empty:hidden md:col-start-3 md:row-start-1 md:justify-self-end">
                <AppButton
                  v-if="!enrollment && course?.kind !== 'tutorial'"
                  size="sm"
                  @click="enrollFromPlayer"
                >
                  <span class="truncate">{{ $t('learn.player.enrollToTrack') }}</span>
                </AppButton>
                <AppButton
                  v-else-if="showsInlineMarkComplete && elementStatus(currentElement.id) !== 'completed'"
                  variant="outline"
                  size="sm"
                  class="min-w-0 whitespace-nowrap border-emerald-500/40 bg-emerald-500/10 text-emerald-700 hover:bg-emerald-500/20 dark:text-emerald-300"
                  :aria-label="$t('learn.player.markComplete')"
                  :title="$t('learn.player.markComplete')"
                  @click="markComplete()"
                >
                  <svg class="md:me-1.5 h-4 w-4 md:h-3.5 md:w-3.5 shrink-0" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2.2" aria-hidden="true">
                    <path stroke-linecap="round" stroke-linejoin="round" d="M5 13l4 4L19 7" />
                  </svg>
                  <span class="max-md:sr-only truncate">{{ $t('learn.player.markComplete') }}</span>
                </AppButton>
              </div>

              <!-- Desktop Center (col 2): Symmetric [ ‹ Previous ] 4 / 12 [ Next › ] Stepper -->
              <div class="inline-flex shrink-0 items-center max-md:overflow-hidden max-md:rounded-lg max-md:ring-1 max-md:ring-inset max-md:ring-border max-md:bg-muted/40 md:col-start-2 md:row-start-1 md:justify-self-center md:gap-2">
                <button
                  type="button"
                  class="inline-flex max-md:min-h-[44px] max-md:min-w-[44px] max-md:justify-center max-md:px-2.5 md:h-8 player-step md:justify-center md:rounded-lg md:border md:border-border md:bg-muted/50 md:px-3 items-center gap-1.5 text-xs font-medium text-foreground transition-colors hover:bg-muted disabled:opacity-40 disabled:pointer-events-none"
                  :disabled="!hasPrevElement"
                  :aria-label="stepLabels.previous"
                  @click="goToPrev"
                >
                  <svg class="h-4 w-4 md:h-3.5 md:w-3.5 rtl:rotate-180" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true">
                    <path stroke-linecap="round" stroke-linejoin="round" d="M15 19l-7-7 7-7" />
                  </svg>
                  <span class="player-step-label hidden md:inline">{{ stepLabels.previous }}</span>
                </button>

                <span class="player-count hidden md:inline-flex items-center justify-center h-8 min-w-[3.25rem] px-2 font-mono text-[11px] font-medium tabular-nums text-muted-foreground select-none">
                  {{ activeFlatIndex + 1 }} / {{ flatElements.length }}
                </span>

                <button
                  v-if="isLastElement"
                  type="button"
                  class="inline-flex max-md:min-h-[44px] max-md:min-w-[44px] max-md:justify-center max-md:px-3 md:h-8 player-step md:justify-center md:rounded-lg md:border md:border-primary md:px-3 items-center gap-1.5 bg-primary text-xs font-semibold text-primary-foreground transition-opacity hover:opacity-90 disabled:opacity-40 disabled:pointer-events-none"
                  :disabled="claiming || !canFinish"
                  :title="canFinish ? undefined : $t('learn.player.finishDisabledHint')"
                  @click="finishCourse"
                >
                  <span class="max-md:sr-only">{{ $t('learn.player.finishCourse') }}</span>
                  <svg class="h-4 w-4 md:h-3.5 md:w-3.5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2.2" aria-hidden="true">
                    <path stroke-linecap="round" stroke-linejoin="round" d="M5 13l4 4L19 7" />
                  </svg>
                </button>
                <button
                  v-else
                  type="button"
                  class="inline-flex max-md:min-h-[44px] max-md:min-w-[44px] max-md:justify-center max-md:px-3 md:h-8 player-step md:justify-center md:rounded-lg md:border md:px-3 items-center gap-1.5 text-xs font-semibold transition-colors disabled:opacity-40 disabled:pointer-events-none"
                  :class="stepIsSecondary ? 'md:border-border md:bg-muted/50 text-foreground hover:bg-muted' : 'md:border-primary bg-primary text-primary-foreground hover:bg-primary/90'"
                  :disabled="!hasNextElement"
                  :aria-label="stepLabels.next"
                  @click="goToNext"
                >
                  <span class="max-md:sr-only">{{ stepLabels.next }}</span>
                  <svg class="h-4 w-4 md:h-3.5 md:w-3.5 rtl:rotate-180" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true">
                    <path stroke-linecap="round" stroke-linejoin="round" d="M9 5l7 7-7 7" />
                  </svg>
                </button>
              </div>
            </div>
          </div>
        </div>
      </div>

      <NotesDock
        v-if="notesOpen && canUseNotes"
        :source="noteCaptureSource"
        :notes="courseNotesList"
        :quote="selectedText"
        @close="notesOpen = false"
        @jump="jumpToNote"
        @quoted="selectedText = ''"
      />
    </div>

    <MobileTabBar v-if="tabsAllowed && showTabs" />

    <AppModal :open="feedbackOpen" :title="t('learn.player.feedbackTitle')" @close="feedbackOpen = false">
      <div v-if="feedbackSaved" class="py-6 text-center">
        <div class="mx-auto flex h-12 w-12 items-center justify-center rounded-full bg-success/10 text-success-text">
          <svg class="h-6 w-6" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2"><path stroke-linecap="round" stroke-linejoin="round" d="m5 13 4 4L19 7" /></svg>
        </div>
        <h3 class="mt-3 font-semibold">{{ t('learn.player.feedbackThanks') }}</h3>
        <p class="mt-1 text-sm text-muted-foreground">{{ t('learn.player.feedbackSaved') }}</p>
        <AppButton type="button" class="mt-5" @click="feedbackOpen = false">{{ t('common.actions.done') }}</AppButton>
      </div>
      <form v-else :id="feedbackFormId" class="space-y-5" @submit.prevent="submitFeedback">
        <p class="text-sm text-muted-foreground">{{ t('learn.player.feedbackIntro') }}</p>
        <fieldset>
          <legend class="mb-2 text-sm font-medium">{{ t('learn.player.feedbackRating') }}</legend>
          <div class="flex gap-2">
            <button
              v-for="rating in 5"
              :key="rating"
              :data-modal-initial-focus="rating === 1 || undefined"
              type="button"
              class="flex h-10 w-10 items-center justify-center rounded-lg border text-sm font-semibold transition-colors"
              :class="feedbackRating === rating ? 'border-primary bg-primary text-primary-foreground' : 'border-border hover:border-primary/50'"
              :aria-label="t('learn.player.feedbackRatingValue', { rating })"
              @click="feedbackRating = rating"
            >{{ rating }}</button>
          </div>
        </fieldset>
        <AppTextarea v-model="feedbackComment" :label="t('learn.player.feedbackComment')" :placeholder="t('learn.player.feedbackPlaceholder')" :maxlength="4000" :rows="4" />
        <p v-if="feedbackError" role="alert" class="text-sm text-error">{{ feedbackError }}</p>
      </form>
      <template v-if="!feedbackSaved" #footer>
        <div class="flex flex-wrap justify-end gap-2">
          <AppButton type="button" variant="ghost" @click="feedbackOpen = false">{{ t('common.actions.cancel') }}</AppButton>
          <AppButton type="submit" :form="feedbackFormId" :loading="feedbackSaving" :disabled="feedbackRating === 0">{{ t('learn.player.feedbackSubmit') }}</AppButton>
        </div>
      </template>
    </AppModal>

    <!-- ============================== -->
    <!-- Course content drawer -->
    <Teleport to="body">
      <Transition
        enter-active-class="transition-opacity duration-(--duration-fast) ease-out"
        enter-from-class="opacity-0"
        leave-active-class="transition-opacity duration-(--duration-fast) ease-in"
        leave-to-class="opacity-0"
      >
        <div
          v-if="mobileNavOpen && (phone || !isTutorial)"
          class="fixed inset-0 z-[120] bg-black/50 lg:hidden"
          @click.self="mobileNavOpen = false"
        >
          <div
            ref="drawer" role="dialog" aria-modal="true" :aria-label="$t('learn.player.chapters')" tabindex="-1"
            class="absolute inset-y-0 start-0 w-[min(88%,24rem)] overflow-y-auto overscroll-contain border-e border-border bg-card safe-area-bottom shadow-xl"
          >

            <div class="sticky top-0 z-10 bg-card px-4 pt-[calc(0.625rem+var(--sat,env(safe-area-inset-top)))] pb-3">
              <div class="flex items-center justify-between">
                <h2 class="text-sm font-semibold text-foreground">{{ $t('learn.player.chapters') }}</h2>
                <button
                  class="grid size-11 place-items-center rounded-md text-muted-foreground active:bg-muted"
                  :aria-label="$t('learn.player.closeChapterNav')"
                  @click="mobileNavOpen = false"
                >
                  <svg class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                    <path stroke-linecap="round" stroke-linejoin="round" d="M6 18L18 6M6 6l12 12" />
                  </svg>
                </button>
              </div>
              <div class="mt-2 flex items-center gap-2">
                <div class="h-1.5 flex-1 overflow-hidden rounded-full bg-muted/40">
                  <div
                    class="progress-fill h-full rounded-full"
                    :class="progressPercent === 100 ? 'bg-emerald-500' : 'bg-primary'"
                    :style="{ width: `${progressPercent}%` }"
                  />
                </div>
                <span class="text-[11px] text-muted-foreground">{{ completedElements }}/{{ totalElements }}</span>
              </div>
            </div>

            <!-- Chapter accordion -->
            <div class="px-2 pb-2">
              <div v-for="(ch, chIndex) in chapters" :key="ch.id" class="mb-1">
                <button
                  class="flex w-full items-center gap-2 rounded-lg px-2 py-2.5 text-start active:bg-muted/50"
                  @click="toggleChapterExpanded(ch.id)"
                >
                  <span
                    class="flex h-5 w-5 shrink-0 items-center justify-center rounded text-[10px] font-bold"
                    :class="(elements[ch.id] ?? []).length > 0 && (elements[ch.id] ?? []).every(el => elementStatus(el.id) === 'completed')
                      ? 'bg-emerald-100 text-emerald-700 dark:bg-emerald-900/30 dark:text-emerald-400'
                      : 'bg-muted/40 text-muted-foreground'"
                  >
                    <svg v-if="(elements[ch.id] ?? []).length > 0 && (elements[ch.id] ?? []).every(el => elementStatus(el.id) === 'completed')" class="h-3 w-3" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2.5">
                      <path stroke-linecap="round" stroke-linejoin="round" d="M5 13l4 4L19 7" />
                    </svg>
                    <template v-else>{{ chIndex + 1 }}</template>
                  </span>
                  <span class="min-w-0 flex-1 truncate text-xs font-medium uppercase tracking-wide text-muted-foreground">
                    {{ ch.title }}
                  </span>
                  <svg
                    class="h-4 w-4 shrink-0 text-muted-foreground transition-transform"
                    :class="expandedChapters.has(ch.id) ? 'rotate-180' : ''"
                    fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2"
                  >
                    <path stroke-linecap="round" stroke-linejoin="round" d="M19 9l-7 7-7-7" />
                  </svg>
                </button>

                <div v-show="expandedChapters.has(ch.id)" class="ps-1">
                  <button
                    v-for="el in elements[ch.id] ?? []"
                    :key="el.id"
                    class="flex w-full items-center gap-2.5 rounded-lg px-2 py-2.5 text-sm active:bg-muted/50"
                    :class="activeElement === el.id
                      ? 'bg-primary/10 text-primary-text font-medium ring-1 ring-primary/20'
                      : 'text-muted-foreground'"
                    @click="selectFromMobileNav(ch.id, el.id)"
                  >
                    <span
                      class="flex h-5 w-5 shrink-0 items-center justify-center rounded-full border"
                      :class="elementStatus(el.id) === 'completed'
                        ? 'border-emerald-500 bg-emerald-500 text-white'
                        : activeElement === el.id
                          ? 'border-primary bg-primary/10'
                          : elementStatus(el.id) === 'in_progress'
                            ? 'border-amber-400 bg-amber-400/10'
                            : 'border-border'"
                    >
                      <svg v-if="elementStatus(el.id) === 'completed'" class="h-2.5 w-2.5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="3">
                        <path stroke-linecap="round" stroke-linejoin="round" d="M5 13l4 4L19 7" />
                      </svg>
                      <svg v-else class="h-2.5 w-2.5" :class="activeElement === el.id ? '' : 'opacity-50'" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                        <path stroke-linecap="round" stroke-linejoin="round" :d="elementTypeIcon(el.element_type)" />
                      </svg>
                    </span>
                    <span class="truncate text-start text-[13px]">{{ el.title }}</span>
                  </button>
                </div>
              </div>
            </div>
            <router-link v-if="currentElement && !isAssessment && !sentinelStarted" class="block px-4 py-2 text-primary underline"
              :to="{ name: 'learner-notebook', query: { course: courseId, element: currentElement.id } }">
              {{ $t('learn.notebook.openLesson') }}
            </router-link>
          </div>
        </div>
      </Transition>
    </Teleport>
  </div>
</template>

<style scoped>
/* The footer shares its width with the sidebar and the outline, so it adapts
   to its own room rather than to the window. */
@media (width >= 768px) {
  .player-footer { container: player-footer / inline-size; }
  .player-step { min-width: 5.75rem; }
  @container player-footer (width < 46rem) {
    .player-step { min-width: 0; }
    .player-step-label { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
  }
  /* The lesson's own header repeats the count. */
  @container player-footer (width < 42rem) {
    .player-count { display: none; }
  }
}
@media (width < 768px) {
  .player-actions :deep(.btn) {
    min-width: 44px;
    min-height: 44px;
    padding: 0 6px;
  }
  .player-actions :deep(.btn-label) { min-width: 0; }
}
@media (width >= 768px) {
  .player-actions :deep(.btn) {
    height: 2rem;
    padding-block: 0;
  }
}

.progress-fill {
  transition: width var(--duration-emphasis) var(--ease-settle);
}

.focus-dimmed {
  opacity: 0.6;
  transition: opacity var(--duration-fast) ease-out;
}
.focus-dimmed:hover,
.focus-dimmed:focus-within {
  opacity: 1;
}

/* Reading mode (phone text lessons): the bars overlay the lesson, which pads
   its ends by their heights, and leave by a transform so they stay in the
   accessibility tree and the tab order. Clipping, not hiding: an overflow
   clip is no scroll container, so focusing a hidden bar cannot scroll it in. */
.reading-frame,
.reading-clip {
  position: relative;
  /* A clip is no scroll container, so it no longer zeroes the flex minimum. */
  min-height: 0;
  overflow: hidden;
  overflow: clip;
}
.reading-frame .lesson-body {
  padding-top: var(--reading-top);
  padding-bottom: var(--reading-bottom);
  scroll-padding-top: var(--reading-top);
  scroll-padding-bottom: var(--reading-bottom);
}
.reading-bar {
  position: absolute;
  inset-inline: 0;
  z-index: 20;
  /* Solid over the lesson text it now covers. */
  background-color: var(--color-card);
  transition: transform var(--transition-base);
}
.reading-bar-top { top: 0; }
.reading-bar-bottom { bottom: 0; }
.reading-bar-top.reading-bar-hidden { transform: translateY(-100%); }
.reading-bar-bottom.reading-bar-hidden { transform: translateY(100%); }
.reading-rail {
  position: absolute;
  inset-inline: 0;
  top: 0;
  z-index: 10;
  height: 4px;
  background: var(--color-muted);
}
.reading-rail:focus-visible {
  outline: 2px solid var(--color-ring);
  outline-offset: 0;
}
/* A larger touch target than the 4 px it draws. */
.reading-rail::after {
  content: '';
  position: absolute;
  inset: 0 0 -16px;
}

:deep(.note-anchor-flash) {
  border-radius: 0.375rem;
  background-color: color-mix(in srgb, var(--app-primary) 18%, transparent);
  transition: background-color var(--duration-emphasis) ease;
}

</style>

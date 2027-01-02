// Element dispatch registry for the Player.
//
// Phase 0 of the plugin system (see docs/plugins.md):
// replaces the v-if chain in Player.vue with a typed registry. Phase 1+ will
// register plugin-loaded components through `registerElementBinding` so the
// dispatch path is identical for built-ins and community plugins.

import type { Component } from 'vue'
import type { CourseNote, Element, ElementProgress, QuizResult } from '@/types'
import VideoPlayer from '@/components/course/VideoPlayer.vue'
import TextContent from '@/components/course/TextContent.vue'
import PdfViewer from '@/components/course/PdfViewer.vue'
import QuizEngine from '@/components/course/QuizEngine.vue'
import McqQuestion from '@/components/course/McqQuestion.vue'
import EssayInput from '@/components/course/EssayInput.vue'
import DownloadableElement from '@/components/course/DownloadableElement.vue'
import InteractivePlaceholder from '@/components/course/InteractivePlaceholder.vue'
import UnknownElement from '@/components/course/UnknownElement.vue'
import PluginHost from '@/components/plugin/PluginHost.vue'
import PackagePlayer from '@/components/course/package/PackagePlayer.vue'

// Context the Player provides to every dispatched element binding. Bindings
// pull whatever they need out of this; the host owns all stateful concerns
// (download lifecycle, completion progress, labels, enrollment) so element
// components stay thin and the same registry shape works for plugins later.
export interface ElementHostContext {
  courseId: string
  element: Element
  isCompleted: boolean
  downloading: boolean
  downloadError: string | null
  /** Enrollment the learner is taking this element under. `null` while
   *  browsing without enrolling — graded plugin submissions require an
   *  enrollment id and refuse to grade otherwise. */
  enrollmentId: string | null
  /** Active Sentinel integrity session id, or `null` when monitoring is not
   *  running. Graded plugins forward it so the earned credential is bound to
   *  the session and carries its assurance level. */
  integritySessionId: string | null
  /** True once the course/enrollment is completed. Assessment elements
   *  become read-only: prior responses are shown but can't be re-submitted. */
  readOnly: boolean
  /** Initial timestamp (?t=...) for deep-linking into a video note. */
  videoInitialTimestamp: number | null
  /** Imperative seek trigger when jumping to a timestamped note on the active video. */
  videoSeekRequest: { seconds: number; nonce: number } | null
  /** Learner notes anchored to the active lesson (used for timeline pins). */
  lessonNotes: CourseNote[]
  /** Whether the learner may take notes on this element (false during assessments). */
  canTakeNotes: boolean
  onTextReady: () => void
  onDownload: () => void
  onComplete: () => void
  onScoredComplete: (score: number) => void
  onQuizComplete: (result: QuizResult) => void
  onVideoTimeUpdate: (seconds: number, duration: number, chapterTitle: string | null) => void
  onVideoAddNote: (payload: { seconds: number; duration: number; chapterTitle: string | null }) => void
  /** A package element's progress, written by the host from the package's
   *  own (self-reported) result. */
  onRecordedProgress: (progress: ElementProgress) => void
  /** The element's stored progress, if any. */
  progress: ElementProgress | null
  /** Who published the course, shown on the package label; `null` for a
   *  package file the learner opened on this device. */
  publisher: string | null
  elementTypeLabel: (type: string) => string
}

export interface ElementBinding {
  component: Component
  props: (ctx: ElementHostContext) => Record<string, unknown>
  events: (ctx: ElementHostContext) => Record<string, (...args: never[]) => void>
}

const builtinRegistry = new Map<string, ElementBinding>([
  ['video', {
    component: VideoPlayer,
    props: ({ courseId, element, videoInitialTimestamp, videoSeekRequest, lessonNotes, canTakeNotes }) => ({
      contentCid: element.content_cid,
      title: element.title,
      captions: element.captions,
      titleInPhoneHeader: true,
      fitContainer: true,
      courseId,
      elementId: element.id,
      initialTimestamp: videoInitialTimestamp,
      seekRequest: videoSeekRequest,
      notes: lessonNotes,
      canTakeNotes,
    }),
    events: ({ onComplete, onVideoTimeUpdate, onVideoAddNote }) => ({
      complete: onComplete,
      timeupdate: onVideoTimeUpdate as (...args: never[]) => void,
      'add-note': onVideoAddNote as (...args: never[]) => void,
    }),
  }],
  ['text', {
    component: TextContent,
    props: ({ element }) => ({
      contentCid: element.content_cid,
      contentInline: element.content_inline,
    }),
    events: ({ onComplete, onTextReady }) => ({ complete: onComplete, ready: onTextReady }),
  }],
  ['pdf', {
    component: PdfViewer,
    props: ({ element }) => ({
      contentCid: element.content_cid,
      pageCount: (element as { page_count?: number }).page_count,
    }),
    events: ({ onComplete }) => ({ complete: onComplete }),
  }],
  ['downloadable', {
    component: DownloadableElement,
    props: ({ element, downloading, downloadError }) => ({
      element,
      downloading,
      error: downloadError,
    }),
    events: ({ onDownload }) => ({ download: onDownload }),
  }],
  ['quiz', {
    component: QuizEngine,
    props: ({ element, enrollmentId, readOnly }) => ({
      contentCid: element.content_cid,
      contentInline: element.content_inline,
      elementId: element.id,
      elementType: element.element_type,
      enrollmentId,
      readOnly,
    }),
    events: ({ onQuizComplete }) => ({ complete: onQuizComplete as (...args: never[]) => void }),
  }],
  ['assessment', {
    component: QuizEngine,
    props: ({ element, enrollmentId, readOnly }) => ({
      contentCid: element.content_cid,
      contentInline: element.content_inline,
      elementId: element.id,
      elementType: element.element_type,
      enrollmentId,
      readOnly,
    }),
    events: ({ onQuizComplete }) => ({ complete: onQuizComplete as (...args: never[]) => void }),
  }],
  ['objective_single_mcq', {
    component: McqQuestion,
    props: ({ element, isCompleted, enrollmentId, readOnly }) => ({
      contentCid: element.content_cid,
      contentInline: element.content_inline,
      elementId: element.id,
      type: 'objective_single_mcq',
      isCompleted,
      enrollmentId,
      readOnly,
    }),
    events: ({ onScoredComplete }) => ({ complete: onScoredComplete as (...args: never[]) => void }),
  }],
  ['objective_multi_mcq', {
    component: McqQuestion,
    props: ({ element, isCompleted, enrollmentId, readOnly }) => ({
      contentCid: element.content_cid,
      contentInline: element.content_inline,
      elementId: element.id,
      type: 'objective_multi_mcq',
      isCompleted,
      enrollmentId,
      readOnly,
    }),
    events: ({ onScoredComplete }) => ({ complete: onScoredComplete as (...args: never[]) => void }),
  }],
  ['subjective_mcq', {
    component: McqQuestion,
    props: ({ element, isCompleted, enrollmentId, readOnly }) => ({
      contentCid: element.content_cid,
      contentInline: element.content_inline,
      elementId: element.id,
      type: 'subjective_mcq',
      isCompleted,
      enrollmentId,
      readOnly,
    }),
    events: ({ onScoredComplete }) => ({ complete: onScoredComplete as (...args: never[]) => void }),
  }],
  ['essay', {
    component: EssayInput,
    props: ({ element, isCompleted, enrollmentId, readOnly }) => ({
      contentCid: element.content_cid,
      contentInline: element.content_inline,
      elementId: element.id,
      isCompleted,
      enrollmentId,
      readOnly,
    }),
    events: ({ onScoredComplete }) => ({ complete: onScoredComplete as (...args: never[]) => void }),
  }],
  ['interactive', {
    component: InteractivePlaceholder,
    props: ({ element }) => ({
      contentCid: element.content_cid,
      contentInline: element.content_inline,
    }),
    events: () => ({}),
  }],
  // Phase 1 of the community plugin system: an element with
  // element_type === 'plugin' and a non-NULL plugin_id dispatches to a
  // sandboxed iframe via PluginHost. Built-ins remain in this registry
  // unchanged; plugins are an additional dispatch path, not a replacement.
  // Phase 2 wires `enrollmentId` through so graded plugins can persist
  // their submission bundle to element_submissions.
  ['plugin', {
    component: PluginHost,
    props: ({ element, enrollmentId, integritySessionId }) => ({
      element,
      mode: 'learn',
      enrollmentId,
      integritySessionId,
    }),
    events: ({ onComplete, onScoredComplete, onRecordedProgress }) => ({
      progress: onRecordedProgress as (...args: never[]) => void,
      complete: onComplete,
      'scored-complete': onScoredComplete as (...args: never[]) => void,
    }),
  }],
  // A standards package (SCORM) in the package player. Its result is the
  // package's own report: the host writes element progress and the player
  // passes it up; it never grades and never completes through onComplete.
  ['package', {
    component: PackagePlayer,
    props: ({ element, enrollmentId, publisher, progress }) => ({
      element,
      enrollmentId,
      publisher,
      progress,
    }),
    events: ({ onRecordedProgress }) => ({ progress: onRecordedProgress as (...args: never[]) => void }),
  }],
])

const fallbackBinding: ElementBinding = {
  component: UnknownElement,
  props: ({ element, elementTypeLabel }) => ({
    element,
    label: elementTypeLabel(element.element_type),
  }),
  events: () => ({}),
}

export function resolveElementBinding(elementType: string): ElementBinding {
  return builtinRegistry.get(elementType) ?? fallbackBinding
}

// Future extension point for Phase 1+ plugin registration. Plugins will call
// this with their CID-derived element_type and a binding that mounts a
// PluginIframe. Built-ins can be overridden but doing so should be exceptional.
export function registerElementBinding(elementType: string, binding: ElementBinding): void {
  builtinRegistry.set(elementType, binding)
}

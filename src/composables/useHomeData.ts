// What Home last showed, kept while the profile is open. Coming back to Home
// draws this at once and refreshes it in place, so its cards neither empty nor
// arrive again. Locking the profile forgets all of it, and `current()` keeps a
// read that was still under way from putting it back.
import { ref, shallowRef } from 'vue'
import type { Course, DerivedSkillState, Enrollment, FamilyActivity, FullReputationAssertion, InboxItem, LearningPath, PublicSkillGraph } from '@/types'
import type { HomeLearningTrend } from './useHomeLearningTrend'
import { onProfileLocked } from './useProfiles'

/** Home's courses and enrolments have been read at least once. */
const loaded = ref(false)
const courses = ref<Course[]>([])
const enrollments = ref<Enrollment[]>([])
const reputation = ref<FullReputationAssertion[]>([])
const usernameConflict = ref<{ username: string; winner_did: string } | null>(null)
const myGraph = ref<PublicSkillGraph | null>(null)
/** Same per-skill states the Credentials page averages, so the two agree. */
const derivedStates = ref<DerivedSkillState[]>([])
const confidenceLoading = ref(true)
const confidenceUnavailable = ref(false)
const goalPaths = ref<Record<string, LearningPath>>({})
const guardianChildCount = ref(0)
const instructorInboxItems = ref<InboxItem[]>([])
const familyPlannerActivities = ref<FamilyActivity[]>([])
const learningTrend = shallowRef<HomeLearningTrend | null>(null)
let generation = 0

onProfileLocked(() => {
  generation += 1
  loaded.value = false
  courses.value = []
  enrollments.value = []
  reputation.value = []
  usernameConflict.value = null
  myGraph.value = null
  derivedStates.value = []
  confidenceLoading.value = true
  confidenceUnavailable.value = false
  goalPaths.value = {}
  learningTrend.value = null
  guardianChildCount.value = 0
  instructorInboxItems.value = []
  familyPlannerActivities.value = []
})

export function useHomeData() {
  const started = generation
  return {
    loaded, courses, enrollments, reputation, usernameConflict, myGraph, derivedStates,
    confidenceLoading, confidenceUnavailable, goalPaths, guardianChildCount, instructorInboxItems, familyPlannerActivities, learningTrend,
    /** The profile this Home was opened for is still open. */
    current: () => started === generation,
  }
}

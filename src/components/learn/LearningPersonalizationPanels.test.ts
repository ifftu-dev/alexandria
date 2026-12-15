import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { computed, ref } from 'vue'
import StudyPlannerPanel from './StudyPlannerPanel.vue'
import RevisionDeckPanel from './RevisionDeckPanel.vue'
import LearningAnalyticsPanel from './LearningAnalyticsPanel.vue'
import {
  clearLearningPersonalizationCache,
  resetLearningPersonalizationHandles,
  useLearningPersonalization,
} from '@/composables/useLearningPersonalization'
import type { CourseStudySnapshot } from '@/composables/useLearningInsights'
import type { SavedRecallQuestion } from '@/types'

vi.mock('vue-i18n', () => ({ useI18n: () => ({ t: (key: string) => key }) }))
vi.mock('@/composables/useProfiles', () => {
  const activeProfileId = ref<string | null>('profile-learn')
  return {
    useProfiles: () => ({
      activeProfileId,
      activeProfile: computed(() => ({ id: activeProfileId.value })),
    }),
  }
})
vi.mock('@/composables/profileSession', () => ({ getProfileSessionToken: () => 'profile-learn' }))
vi.mock('@/composables/useSettings', () => ({
  useSettings: () => ({ entries: ref([]), byKey: computed(() => new Map()) }),
  useSetting: () => ({ value: null, ref: ref(null), set: vi.fn(), reset: vi.fn() }),
}))

const snapshots: CourseStudySnapshot[] = [
  {
    enrollment: {
      id: 'enr-1',
      course_id: 'course-1',
      enrolled_at: '2026-12-01T00:00:00Z',
      completed_at: null,
      status: 'active',
      updated_at: '2026-12-14T00:00:00Z',
      course_document_cid: null,
      course_document_version: null,
      completion_policy_json: null,
      last_element_id: 'el-2',
    },
    course: {
      id: 'course-1',
      title: 'Distributed Systems',
      description: null,
      author_address: 'author',
      author_name: null,
      content_cid: null,
      thumbnail_cid: null,
      thumbnail_svg: null,
      tags: null,
      skill_ids: null,
      version: 1,
      status: 'published',
      published_at: null,
      on_chain_tx: null,
      created_at: '',
      updated_at: '',
      kind: 'course',
    },
    totalElements: 4,
    completedElements: 1,
    remainingElements: 3,
    progressPercent: 25,
    remainingMinutes: 45,
    completedMinutes: 15,
    averageScore: 0.7,
    scoredCount: 1,
    nextElement: { id: 'el-2', title: 'Consensus', elementType: 'text', estimatedMinutes: 15 },
    reviewCandidates: [
      {
        key: 'course:course-1:el-1',
        courseId: 'course-1',
        courseTitle: 'Distributed Systems',
        elementId: 'el-1',
        lessonTitle: 'Quorum Quiz',
        reason: 'low_score',
        scorePercent: 70,
        completedAt: '2026-12-12T00:00:00Z',
      },
    ],
    recentCompletedTimestamps: [Date.now() - 2 * 24 * 60 * 60 * 1000],
  },
]

const questions: SavedRecallQuestion[] = [
  {
    id: 'q-1',
    course_id: 'course-1',
    element_id: 'el-1',
    lesson_title: 'Quorum Quiz',
    question_text: 'What is a quorum intersection?',
  },
]

const stubs = {
  RouterLink: { name: 'RouterLink', props: ['to'], template: '<a :href="JSON.stringify(to)"><slot /></a>' },
}

describe('Track 08 learning personalization panels', () => {
  beforeEach(() => {
    window.localStorage.clear()
    resetLearningPersonalizationHandles()
  })

  afterEach(() => {
    clearLearningPersonalizationCache()
    window.localStorage.clear()
  })

  it('StudyPlannerPanel personalizes study pace & days and links to the next real lesson', async () => {
    const wrapper = mount(StudyPlannerPanel, {
      props: { snapshots },
      global: { mocks: { $t: (k: string) => k }, stubs },
    })

    expect(wrapper.text()).toContain('Distributed Systems')
    const link = wrapper.findComponent({ name: 'RouterLink' })
    expect(link.props('to')).toEqual({ name: 'learn', params: { id: 'course-1' }, query: { element: 'el-2' } })

    const intensiveBtn = wrapper.findAll('button').find(b => b.text() === 'learn.planner.paces.intensive')
    await intensiveBtn!.trigger('click')
    expect(useLearningPersonalization().plannerPace.value).toBe('intensive')

    await wrapper.get('[data-reset-planner]').trigger('click')
    expect(useLearningPersonalization().plannerPace.value).toBe('balanced')
  })

  it('RevisionDeckPanel shows recall and low-score items, emits review-recall, and respects auto-prompt', async () => {
    const wrapper = mount(RevisionDeckPanel, {
      props: { questions, snapshots },
      global: { mocks: { $t: (k: string) => k }, stubs },
    })

    expect(wrapper.text()).toContain('What is a quorum intersection?')
    expect(wrapper.text()).toContain('Quorum Quiz')

    const retireBtn = wrapper.findAll('button').find(b => b.text() === 'learn.notebook.retire')
    await retireBtn!.trigger('click')
    expect(wrapper.emitted('review-recall')).toEqual([['q-1', true]])

    // Pause automatic prompts
    await wrapper.get('[role="switch"]').trigger('click')
    expect(wrapper.text()).toContain('learn.revision.pausedNote')

    await wrapper.get('[data-reset-revision]').trigger('click')
    expect(useLearningPersonalization().revisionAutoPrompt.value).toBe(true)
  })

  it('LearningAnalyticsPanel toggles pace & retention widgets and resets cleanly', async () => {
    const wrapper = mount(LearningAnalyticsPanel, {
      props: { snapshots, recallCount: 1 },
      global: { mocks: { $t: (k: string) => k }, stubs },
    })

    expect(wrapper.find('[data-analytics-pace]').exists()).toBe(true)
    expect(wrapper.find('[data-analytics-retention]').exists()).toBe(true)
    expect(wrapper.text()).toContain('Distributed Systems')

    const switches = wrapper.findAll('[role="switch"]')
    await switches[0]!.trigger('click')
    expect(wrapper.find('[data-analytics-pace]').exists()).toBe(false)

    await wrapper.get('[data-reset-analytics]').trigger('click')
    expect(wrapper.find('[data-analytics-pace]').exists()).toBe(true)
  })
})

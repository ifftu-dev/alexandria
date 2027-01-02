import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { mount } from '@vue/test-utils'
import { computed, ref, type Ref } from 'vue'
import type { SettingEntry } from '@/composables/useSettings'
import { LEARNING_PERSONALIZATION_DEFINITIONS } from '@/composables/learningPersonalizationRegistry'
import type { CourseStudySnapshot } from '@/composables/useLearningInsights'
import type { SavedRecallQuestion } from '@/types'

const state = vi.hoisted(() => ({
  registryEntries: null as Ref<SettingEntry[]> | null,
}))

vi.mock('vue-i18n', () => ({
  useI18n: () => ({
    t: (key: string, params?: Record<string, unknown>) =>
      params ? `${key}:${JSON.stringify(params)}` : key,
  }),
}))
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
vi.mock('@/composables/useSettings', () => {
  state.registryEntries = ref<SettingEntry[]>([])
  const byKey = computed(() => {
    const map = new Map<string, SettingEntry>()
    for (const entry of state.registryEntries!.value) map.set(entry.key, entry)
    return map
  })
  return {
    useSettings: () => ({ entries: state.registryEntries!, byKey }),
    useSetting: <T,>(key: string) => {
      const local = computed<T | null>(() => {
        const entry = byKey.value.get(key)
        if (!entry) return null
        if (entry.kind === 'bool') return (entry.current_value === 'true') as T
        if (entry.kind === 'int') return Number.parseInt(entry.current_value, 10) as T
        if (entry.kind === 'json') return JSON.parse(entry.current_value) as T
        return entry.current_value as T
      })
      return {
        get value() { return local.value },
        ref: local,
        set: async (value: T) => {
          const entry = state.registryEntries!.value.find(item => item.key === key)
          if (entry) {
            entry.current_value = entry.kind === 'json' ? JSON.stringify(value) : String(value)
            entry.is_default = false
          }
        },
        reset: async () => {
          const entry = state.registryEntries!.value.find(item => item.key === key)
          if (entry) {
            entry.current_value = entry.default_value
            entry.is_default = true
          }
        },
      }
    },
  }
})

import StudyPlannerPanel from './StudyPlannerPanel.vue'
import RevisionDeckPanel from './RevisionDeckPanel.vue'
import LearningAnalyticsPanel from './LearningAnalyticsPanel.vue'
import {
  resetLearningPersonalizationHandles,
  useLearningPersonalization,
} from '@/composables/useLearningPersonalization'

function buildAllEntries(): SettingEntry[] {
  return LEARNING_PERSONALIZATION_DEFINITIONS.map(def => {
    const encoded = def.kind === 'json' ? JSON.stringify(def.defaultValue) : String(def.defaultValue)
    return {
      key: def.key,
      scope: def.scope,
      category: def.category,
      label: def.label,
      description: def.description,
      kind: def.kind,
      default_value: encoded,
      current_value: encoded,
      is_default: true,
    }
  })
}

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
    completedEntries: [{ timestampMs: Date.now() - 2 * 24 * 60 * 60 * 1000, minutes: 15 }],
  },
]

const questions: SavedRecallQuestion[] = [
  {
    id: 'q-1',
    course_id: 'course-1',
    element_id: 'el-1',
    lesson_title: 'Quorum Quiz',
    question_text: 'What is a quorum intersection?',
    answer: 'Any two majorities share a member.',
    note_id: null,
    due_at: '2026-01-01T00:00:00Z',
  },
]

const stubs = {
  RouterLink: { name: 'RouterLink', props: ['to'], template: '<a :href="JSON.stringify(to)"><slot /></a>' },
}

describe('Track 08 learning personalization panels', () => {
  beforeEach(() => {
    state.registryEntries!.value = buildAllEntries()
    resetLearningPersonalizationHandles()
  })

  afterEach(() => {
    resetLearningPersonalizationHandles()
  })

  it('StudyPlannerPanel personalizes study pace, links to next lesson, and surfaces retryable load errors', async () => {
    const wrapper = mount(StudyPlannerPanel, {
      props: { snapshots, error: null },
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

    await wrapper.setProps({ error: 'network error' })
    expect(wrapper.find('[data-planner-error]').exists()).toBe(true)
    await wrapper.get('[data-planner-error] button').trigger('click')
    expect(wrapper.emitted('retry')).toHaveLength(1)
  })

  it('RevisionDeckPanel keeps the manual revision queue usable when auto-prompts are turned off', async () => {
    const wrapper = mount(RevisionDeckPanel, {
      props: { questions, snapshots },
      global: { mocks: { $t: (k: string) => k }, stubs },
    })

    // Auto-prompt banner is shown initially
    expect(wrapper.find('[data-revision-prompt]').exists()).toBe(true)
    expect(wrapper.find('[data-revision-manual-queue]').exists()).toBe(true)
    expect(wrapper.text()).toContain('What is a quorum intersection?')

    // Turning off auto-prompts hides only the in-app prompt banner, keeping manual queue usable
    await wrapper.get('[role="switch"]').trigger('click')
    expect(useLearningPersonalization().revisionAutoPrompt.value).toBe(false)
    expect(wrapper.find('[data-revision-prompt]').exists()).toBe(false)
    expect(wrapper.find('[data-revision-manual-queue]').exists()).toBe(true)

    const retireBtn = wrapper.findAll('button').find(b => b.text() === 'notes.recall.retire')
    await retireBtn!.trigger('click')
    expect(wrapper.emitted('review-recall')).toEqual([['q-1', 'retire']])

    await wrapper.get('[data-reset-revision]').trigger('click')
    expect(useLearningPersonalization().revisionAutoPrompt.value).toBe(true)
    expect(wrapper.find('[data-revision-prompt]').exists()).toBe(true)
  })

  it('LearningAnalyticsPanel aligns pace summary to window days and shows retryable error state', async () => {
    const wrapper = mount(LearningAnalyticsPanel, {
      props: { snapshots, recallCount: 1, error: null },
      global: { mocks: { $t: (k: string) => k }, stubs },
    })

    const paceBlock = wrapper.get('[data-analytics-pace]')
    expect(paceBlock.text()).toContain('"days":30')
    expect(paceBlock.text()).toContain('"completed":15')
    expect(paceBlock.text()).toContain(`"target":${Math.round(150 * (30 / 7))}`)

    await wrapper.setProps({ error: 'failed to read progress' })
    expect(wrapper.find('[data-analytics-error]').exists()).toBe(true)
    await wrapper.get('[data-analytics-error] button').trigger('click')
    expect(wrapper.emitted('retry')).toHaveLength(1)
  })
})

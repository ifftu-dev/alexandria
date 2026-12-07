import type { PlannerWeek } from '@/types'

export function familyPlannerFixture(): PlannerWeek {
  const children: PlannerWeek['children'] = [
    { child_key: 'Mira', display_name: 'Mira', cover_preset: 'garden', cover_image: null, cover_story: '', accent_color: 'copper', chart_pattern: 'solid' },
    { child_key: 'Theo', display_name: 'Theo', cover_preset: 'stars', cover_image: null, cover_story: '', accent_color: 'copper', chart_pattern: 'striped' },
  ]
  return {
    children,
    activities: [
      {
        id: 'buttons',
        title: 'Sort buttons',
        scheduled_day: '2026-12-07',
        duration_minutes: 15,
        status: 'in_progress',
        materials: ['buttons'],
        participants: children.map(({ child_key }, i) => ({
          child_key,
          role_title: i ? 'Count' : 'Sort',
          role_prompt: '',
          completion_state: i ? 'open' : 'finished',
          learner_response: null,
          learner_note: null,
        })),
      },
    ],
    carry_over: [],
    observations: [],
    goals: [],
    duration_minutes: 15,
  }
}

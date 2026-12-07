import type { NotebookCover } from './index'

export type PlannerResponse = 'come_back_later' | 'ask_for_help' | 'done_for_today'
export type GoalActor = 'learner' | 'guardian'
export type GoalIntent = 'learner_personal' | 'adult_assigned' | 'learner_proposal' | 'guardian_proposal'

export interface PlannerChild extends NotebookCover {
  child_key: string
  display_name: string
}
export interface PlannerRole {
  child_key: string
  role_title: string
  role_prompt: string
}
export interface PlannerParticipant extends PlannerRole {
  completion_state: 'open' | 'finished' | 'come_back_later'
  learner_response: PlannerResponse | null
  learner_note: string | null
}
export interface FamilyActivity {
  id: string
  title: string
  scheduled_day: string
  duration_minutes: number
  materials: readonly string[]
  status: 'planned' | 'in_progress' | 'ended'
  participants: readonly PlannerParticipant[]
}
export interface FamilyGoal {
  id: string
  child_key: string
  title: string
  proposed_by: GoalActor
  authorship: 'learner_personal' | 'adult_assigned' | 'shared'
  status: 'proposed' | 'active' | 'completed' | 'retired'
  learner_accepted: boolean
  guardian_accepted: boolean
}
export interface PlannerWeek {
  children: PlannerChild[]
  activities: FamilyActivity[]
  carry_over: FamilyActivity[]
  duration_minutes: number
  observations: { id: string; child_key: string; body: string; observed_on: string }[]
  goals: FamilyGoal[]
}
export type PlannerEdit =
  | {
      kind: 'plan'
      title: string
      scheduled_day: string
      duration_minutes: number
      materials: string[]
      roles: PlannerRole[]
    }
  | { kind: 'start' | 'end'; activity_id: string }
  | { kind: 'finish' | 'resume'; activity_id: string; child_key: string }
  | { kind: 'swap'; activity_id: string; first: string; second: string }
  | {
      kind: 'respond'
      activity_id: string
      child_key: string
      response: PlannerResponse
      note: string | null
    }
  | { kind: 'observe'; child_key: string; observed_on: string; body: string }
  | { kind: 'goal'; child_key: string; title: string; intent: GoalIntent }
  | { kind: 'accept_goal'; child_key: string; goal_id: string; actor: GoalActor }

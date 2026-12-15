// Standalone domain setting definitions for Alexandria Personalization Track 07–08
// (course player/reader, focus experience, study planner, revision, learning analytics).
//
// The shared backend registry (`src-tauri/src/settings/registry.rs`) is owned by
// another track. Once these keys are wired into `registry.rs`, `useLearningPersonalization`
// automatically reads/writes/resets them through `useSetting<T>(key)` with zero
// changes required here. Until then, `useLearningPersonalization` persists them in a
// profile-isolated local store keyed by the active profile ID.

import type { SettingKind, SettingScope } from './useSettings'

export type ReaderFontScale = 'compact' | 'default' | 'large' | 'xlarge'
export type ReaderLineHeight = 'tight' | 'comfortable' | 'relaxed'
export type ReaderMeasure = 'narrow' | 'medium' | 'wide'
export type ReaderFontFamily = 'sans' | 'serif' | 'mono'
export type FocusSessionMinutes = 15 | 25 | 45 | 60
export type StudyDay = 'mon' | 'tue' | 'wed' | 'thu' | 'fri' | 'sat' | 'sun'
export type StudyPace = 'steady' | 'balanced' | 'intensive'
export type RevisionCadence = 'daily' | 'every_two_days' | 'weekly'
export type AnalyticsWindowDays = 7 | 30 | 90

export const READER_FONT_SCALES: readonly ReaderFontScale[] = ['compact', 'default', 'large', 'xlarge']
export const READER_LINE_HEIGHTS: readonly ReaderLineHeight[] = ['tight', 'comfortable', 'relaxed']
export const READER_MEASURES: readonly ReaderMeasure[] = ['narrow', 'medium', 'wide']
export const READER_FONT_FAMILIES: readonly ReaderFontFamily[] = ['sans', 'serif', 'mono']
export const FOCUS_SESSION_MINUTES: readonly FocusSessionMinutes[] = [15, 25, 45, 60]
export const STUDY_DAYS: readonly StudyDay[] = ['mon', 'tue', 'wed', 'thu', 'fri', 'sat', 'sun']
export const STUDY_PACES: readonly StudyPace[] = ['steady', 'balanced', 'intensive']
export const REVISION_CADENCES: readonly RevisionCadence[] = ['daily', 'every_two_days', 'weekly']
export const REVISION_DAILY_LIMITS: readonly number[] = [5, 10, 15, 20]
export const PLANNER_DAILY_GOAL_OPTIONS: readonly number[] = [15, 30, 45, 60, 90]
export const ANALYTICS_WINDOW_OPTIONS: readonly AnalyticsWindowDays[] = [7, 30, 90]

export interface LearningPersonalizationKeyDef<T = unknown> {
  readonly key: string
  readonly scope: SettingScope
  readonly category: 'Learning'
  readonly kind: SettingKind
  readonly label: string
  readonly description: string
  readonly allowedValues?: readonly string[]
  readonly defaultValue: T
}

export const LEARNING_SETTING_KEYS = {
  // Track 07: Course player / reader & focus experience
  READER_FONT_SCALE: 'learning.reader_font_scale',
  READER_LINE_HEIGHT: 'learning.reader_line_height',
  READER_MEASURE: 'learning.reader_measure',
  READER_FONT_FAMILY: 'learning.reader_font_family',
  FOCUS_MODE: 'learning.focus_mode',
  FOCUS_AUTO_HIDE_CHROME: 'learning.focus_auto_hide_chrome',
  FOCUS_DIM_DISTRACTIONS: 'learning.focus_dim_distractions',
  FOCUS_SESSION_MINUTES: 'learning.focus_session_minutes',
  // Track 08: Study planner, revision & learning analytics
  PLANNER_DAILY_GOAL_MINUTES: 'learning.planner_daily_goal_minutes',
  PLANNER_STUDY_DAYS: 'learning.planner_study_days',
  PLANNER_PACE: 'learning.planner_pace',
  REVISION_CADENCE: 'learning.revision_cadence',
  REVISION_DAILY_LIMIT: 'learning.revision_daily_limit',
  REVISION_AUTO_PROMPT: 'learning.revision_auto_prompt',
  ANALYTICS_WINDOW_DAYS: 'learning.analytics_window_days',
  ANALYTICS_SHOW_PACE: 'learning.analytics_show_pace',
  ANALYTICS_SHOW_RETENTION: 'learning.analytics_show_retention',
} as const

export type LearningSettingKey = (typeof LEARNING_SETTING_KEYS)[keyof typeof LEARNING_SETTING_KEYS]

export interface LearningPersonalizationState {
  readerFontScale: ReaderFontScale
  readerLineHeight: ReaderLineHeight
  readerMeasure: ReaderMeasure
  readerFontFamily: ReaderFontFamily
  focusMode: boolean
  focusAutoHideChrome: boolean
  focusDimDistractions: boolean
  focusSessionMinutes: FocusSessionMinutes
  plannerDailyGoalMinutes: number
  plannerStudyDays: StudyDay[]
  plannerPace: StudyPace
  revisionCadence: RevisionCadence
  revisionDailyLimit: number
  revisionAutoPrompt: boolean
  analyticsWindowDays: AnalyticsWindowDays
  analyticsShowPace: boolean
  analyticsShowRetention: boolean
}

export const DEFAULT_LEARNING_PERSONALIZATION: Readonly<LearningPersonalizationState> = {
  readerFontScale: 'default',
  readerLineHeight: 'comfortable',
  readerMeasure: 'medium',
  readerFontFamily: 'sans',
  focusMode: false,
  focusAutoHideChrome: true,
  focusDimDistractions: false,
  focusSessionMinutes: 25,
  plannerDailyGoalMinutes: 30,
  plannerStudyDays: ['mon', 'tue', 'wed', 'thu', 'fri'],
  plannerPace: 'balanced',
  revisionCadence: 'daily',
  revisionDailyLimit: 10,
  revisionAutoPrompt: true,
  analyticsWindowDays: 30,
  analyticsShowPace: true,
  analyticsShowRetention: true,
}

/**
 * Canonical definitions for wiring into `src-tauri/src/settings/registry.rs`.
 * Kept in one array so the integrating track can mirror every key, scope, kind,
 * allowed-values guard, and default verbatim.
 */
export const LEARNING_PERSONALIZATION_DEFINITIONS: readonly LearningPersonalizationKeyDef[] = [
  {
    key: LEARNING_SETTING_KEYS.READER_FONT_SCALE,
    scope: 'sync',
    category: 'Learning',
    kind: 'string',
    label: 'Reader text size',
    description: 'Text size inside reading lessons: compact, default, large, or xlarge.',
    allowedValues: READER_FONT_SCALES,
    defaultValue: DEFAULT_LEARNING_PERSONALIZATION.readerFontScale,
  },
  {
    key: LEARNING_SETTING_KEYS.READER_LINE_HEIGHT,
    scope: 'sync',
    category: 'Learning',
    kind: 'string',
    label: 'Reader line spacing',
    description: 'Line height inside reading lessons: tight, comfortable, or relaxed.',
    allowedValues: READER_LINE_HEIGHTS,
    defaultValue: DEFAULT_LEARNING_PERSONALIZATION.readerLineHeight,
  },
  {
    key: LEARNING_SETTING_KEYS.READER_MEASURE,
    scope: 'sync',
    category: 'Learning',
    kind: 'string',
    label: 'Reader line width',
    description: 'Maximum line measure for reading lessons: narrow, medium, or wide.',
    allowedValues: READER_MEASURES,
    defaultValue: DEFAULT_LEARNING_PERSONALIZATION.readerMeasure,
  },
  {
    key: LEARNING_SETTING_KEYS.READER_FONT_FAMILY,
    scope: 'sync',
    category: 'Learning',
    kind: 'string',
    label: 'Reader typeface',
    description: 'Preferred reading font family: sans, serif, or mono.',
    allowedValues: READER_FONT_FAMILIES,
    defaultValue: DEFAULT_LEARNING_PERSONALIZATION.readerFontFamily,
  },
  {
    key: LEARNING_SETTING_KEYS.FOCUS_MODE,
    scope: 'device',
    category: 'Learning',
    kind: 'bool',
    label: 'Course player focus mode',
    description: 'Hide the chapter sidebar and secondary header chrome while studying on this device.',
    defaultValue: DEFAULT_LEARNING_PERSONALIZATION.focusMode,
  },
  {
    key: LEARNING_SETTING_KEYS.FOCUS_AUTO_HIDE_CHROME,
    scope: 'device',
    category: 'Learning',
    kind: 'bool',
    label: 'Auto-hide reading bars',
    description: 'Hide the mobile player header and footer when scrolling down a reading lesson.',
    defaultValue: DEFAULT_LEARNING_PERSONALIZATION.focusAutoHideChrome,
  },
  {
    key: LEARNING_SETTING_KEYS.FOCUS_DIM_DISTRACTIONS,
    scope: 'sync',
    category: 'Learning',
    kind: 'bool',
    label: 'Dim secondary controls',
    description: 'Soften surrounding player controls until hovered or focused.',
    defaultValue: DEFAULT_LEARNING_PERSONALIZATION.focusDimDistractions,
  },
  {
    key: LEARNING_SETTING_KEYS.FOCUS_SESSION_MINUTES,
    scope: 'sync',
    category: 'Learning',
    kind: 'int',
    label: 'Focus session length',
    description: 'Default study focus timer length in minutes (15, 25, 45, or 60).',
    defaultValue: DEFAULT_LEARNING_PERSONALIZATION.focusSessionMinutes,
  },
  {
    key: LEARNING_SETTING_KEYS.PLANNER_DAILY_GOAL_MINUTES,
    scope: 'sync',
    category: 'Learning',
    kind: 'int',
    label: 'Daily study goal (minutes)',
    description: 'Target study minutes per planned study day.',
    defaultValue: DEFAULT_LEARNING_PERSONALIZATION.plannerDailyGoalMinutes,
  },
  {
    key: LEARNING_SETTING_KEYS.PLANNER_STUDY_DAYS,
    scope: 'sync',
    category: 'Learning',
    kind: 'json',
    label: 'Planned study days',
    description: 'JSON array of weekday codes (mon..sun) included in the weekly study plan.',
    defaultValue: DEFAULT_LEARNING_PERSONALIZATION.plannerStudyDays,
  },
  {
    key: LEARNING_SETTING_KEYS.PLANNER_PACE,
    scope: 'sync',
    category: 'Learning',
    kind: 'string',
    label: 'Study pace',
    description: 'Scheduling pace across active courses: steady, balanced, or intensive.',
    allowedValues: STUDY_PACES,
    defaultValue: DEFAULT_LEARNING_PERSONALIZATION.plannerPace,
  },
  {
    key: LEARNING_SETTING_KEYS.REVISION_CADENCE,
    scope: 'sync',
    category: 'Learning',
    kind: 'string',
    label: 'Revision cadence',
    description: 'How often revision sessions surface due recall questions and review lessons.',
    allowedValues: REVISION_CADENCES,
    defaultValue: DEFAULT_LEARNING_PERSONALIZATION.revisionCadence,
  },
  {
    key: LEARNING_SETTING_KEYS.REVISION_DAILY_LIMIT,
    scope: 'sync',
    category: 'Learning',
    kind: 'int',
    label: 'Daily revision limit',
    description: 'Maximum revision items queued per study session (5, 10, 15, or 20).',
    defaultValue: DEFAULT_LEARNING_PERSONALIZATION.revisionDailyLimit,
  },
  {
    key: LEARNING_SETTING_KEYS.REVISION_AUTO_PROMPT,
    scope: 'sync',
    category: 'Learning',
    kind: 'bool',
    label: 'Prompt revision automatically',
    description: 'Highlight due recall questions and low-score lessons in the notebook.',
    defaultValue: DEFAULT_LEARNING_PERSONALIZATION.revisionAutoPrompt,
  },
  {
    key: LEARNING_SETTING_KEYS.ANALYTICS_WINDOW_DAYS,
    scope: 'sync',
    category: 'Learning',
    kind: 'int',
    label: 'Analytics window (days)',
    description: 'Time window for learning analytics summaries: 7, 30, or 90 days.',
    defaultValue: DEFAULT_LEARNING_PERSONALIZATION.analyticsWindowDays,
  },
  {
    key: LEARNING_SETTING_KEYS.ANALYTICS_SHOW_PACE,
    scope: 'sync',
    category: 'Learning',
    kind: 'bool',
    label: 'Show pace forecast',
    description: 'Display study pace progress and completion forecast in learning analytics.',
    defaultValue: DEFAULT_LEARNING_PERSONALIZATION.analyticsShowPace,
  },
  {
    key: LEARNING_SETTING_KEYS.ANALYTICS_SHOW_RETENTION,
    scope: 'sync',
    category: 'Learning',
    kind: 'bool',
    label: 'Show mastery and retention',
    description: 'Display quiz mastery and revision retention breakdown in learning analytics.',
    defaultValue: DEFAULT_LEARNING_PERSONALIZATION.analyticsShowRetention,
  },
] as const

// ── Value narrowers (guard against stale/unknown stored values) ──────────

export function narrowReaderFontScale(v: unknown): ReaderFontScale {
  return typeof v === 'string' && (READER_FONT_SCALES as readonly string[]).includes(v)
    ? (v as ReaderFontScale)
    : DEFAULT_LEARNING_PERSONALIZATION.readerFontScale
}

export function narrowReaderLineHeight(v: unknown): ReaderLineHeight {
  return typeof v === 'string' && (READER_LINE_HEIGHTS as readonly string[]).includes(v)
    ? (v as ReaderLineHeight)
    : DEFAULT_LEARNING_PERSONALIZATION.readerLineHeight
}

export function narrowReaderMeasure(v: unknown): ReaderMeasure {
  return typeof v === 'string' && (READER_MEASURES as readonly string[]).includes(v)
    ? (v as ReaderMeasure)
    : DEFAULT_LEARNING_PERSONALIZATION.readerMeasure
}

export function narrowReaderFontFamily(v: unknown): ReaderFontFamily {
  return typeof v === 'string' && (READER_FONT_FAMILIES as readonly string[]).includes(v)
    ? (v as ReaderFontFamily)
    : DEFAULT_LEARNING_PERSONALIZATION.readerFontFamily
}

export function narrowFocusSessionMinutes(v: unknown): FocusSessionMinutes {
  const n = typeof v === 'number' ? v : Number(v)
  return (FOCUS_SESSION_MINUTES as readonly number[]).includes(n)
    ? (n as FocusSessionMinutes)
    : DEFAULT_LEARNING_PERSONALIZATION.focusSessionMinutes
}

export function narrowPlannerDailyGoal(v: unknown): number {
  const n = typeof v === 'number' ? v : Number(v)
  return Number.isFinite(n) && n >= 10 && n <= 240
    ? Math.round(n)
    : DEFAULT_LEARNING_PERSONALIZATION.plannerDailyGoalMinutes
}

export function narrowStudyDays(v: unknown): StudyDay[] {
  if (!Array.isArray(v)) return [...DEFAULT_LEARNING_PERSONALIZATION.plannerStudyDays]
  const valid = v.filter((d): d is StudyDay => typeof d === 'string' && (STUDY_DAYS as readonly string[]).includes(d))
  const deduped = STUDY_DAYS.filter(d => valid.includes(d))
  return deduped.length > 0 ? deduped : [...DEFAULT_LEARNING_PERSONALIZATION.plannerStudyDays]
}

export function narrowStudyPace(v: unknown): StudyPace {
  return typeof v === 'string' && (STUDY_PACES as readonly string[]).includes(v)
    ? (v as StudyPace)
    : DEFAULT_LEARNING_PERSONALIZATION.plannerPace
}

export function narrowRevisionCadence(v: unknown): RevisionCadence {
  return typeof v === 'string' && (REVISION_CADENCES as readonly string[]).includes(v)
    ? (v as RevisionCadence)
    : DEFAULT_LEARNING_PERSONALIZATION.revisionCadence
}

export function narrowRevisionDailyLimit(v: unknown): number {
  const n = typeof v === 'number' ? v : Number(v)
  return Number.isFinite(n) && n >= 1 && n <= 50
    ? Math.round(n)
    : DEFAULT_LEARNING_PERSONALIZATION.revisionDailyLimit
}

export function narrowAnalyticsWindowDays(v: unknown): AnalyticsWindowDays {
  const n = typeof v === 'number' ? v : Number(v)
  return (ANALYTICS_WINDOW_OPTIONS as readonly number[]).includes(n)
    ? (n as AnalyticsWindowDays)
    : DEFAULT_LEARNING_PERSONALIZATION.analyticsWindowDays
}

export function narrowBoolean(v: unknown, fallback: boolean): boolean {
  return typeof v === 'boolean' ? v : fallback
}

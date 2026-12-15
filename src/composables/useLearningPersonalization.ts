// Domain personalization composable for Track 07–08:
// course player/reader, focus experience, study planner, revision, and learning analytics.
//
// Reads and writes through `useSetting<T>(key)` whenever a key is registered in
// the backend settings registry (`useSettings().byKey`). For keys not yet wired
// into the shared Rust registry, falls back to a strictly profile-isolated local
// store keyed by the active profile ID (cleared immediately on profile lock or
// switch so preferences never leak across profiles).

import { computed, ref, watch } from 'vue'
import { useProfiles } from './useProfiles'
import { getProfileSessionToken } from './profileSession'
import { useSetting, useSettings } from './useSettings'
import {
  DEFAULT_LEARNING_PERSONALIZATION,
  LEARNING_SETTING_KEYS,
  narrowAnalyticsWindowDays,
  narrowBoolean,
  narrowFocusSessionMinutes,
  narrowPlannerDailyGoal,
  narrowReaderFontFamily,
  narrowReaderFontScale,
  narrowReaderLineHeight,
  narrowReaderMeasure,
  narrowRevisionCadence,
  narrowRevisionDailyLimit,
  narrowStudyDays,
  narrowStudyPace,
  type AnalyticsWindowDays,
  type FocusSessionMinutes,
  type LearningPersonalizationState,
  type LearningSettingKey,
  type ReaderFontFamily,
  type ReaderFontScale,
  type ReaderLineHeight,
  type ReaderMeasure,
  type RevisionCadence,
  type StudyDay,
  type StudyPace,
} from './learningPersonalizationRegistry'

const STORAGE_PREFIX = 'alexandria.learning_personalization.v1:'

type FallbackBucket = Partial<Record<LearningSettingKey, unknown>>

// Reactive module-level store for profile-isolated fallback overrides.
const fallbackOverrides = ref<FallbackBucket>({})
let loadedProfileKey: string | null = null

function resolveProfileScopeKey(): string | null {
  const profiles = useProfiles()
  const id = profiles.activeProfileId?.value ?? profiles.activeProfile?.value?.id ?? null
  if (id) return id
  const session = getProfileSessionToken()
  return session || null
}

function readStorageBucket(profileKey: string): FallbackBucket {
  if (typeof window === 'undefined' || !window.localStorage) return {}
  try {
    const raw = window.localStorage.getItem(`${STORAGE_PREFIX}${profileKey}`)
    if (!raw) return {}
    const parsed: unknown = JSON.parse(raw)
    if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) {
      return parsed as FallbackBucket
    }
  } catch {
    // Ignore malformed local entries and fall back to defaults.
  }
  return {}
}

function writeStorageBucket(profileKey: string, bucket: FallbackBucket): void {
  if (typeof window === 'undefined' || !window.localStorage) return
  try {
    if (Object.keys(bucket).length === 0) {
      window.localStorage.removeItem(`${STORAGE_PREFIX}${profileKey}`)
    } else {
      window.localStorage.setItem(`${STORAGE_PREFIX}${profileKey}`, JSON.stringify(bucket))
    }
  } catch {
    // Storage quota or private-mode restriction: keep in-memory state for this profile.
  }
}

function syncFallbackToProfile(profileKey: string | null): void {
  if (profileKey === loadedProfileKey) return
  loadedProfileKey = profileKey
  if (!profileKey) {
    fallbackOverrides.value = {}
    return
  }
  fallbackOverrides.value = readStorageBucket(profileKey)
}

/**
 * Reset the in-memory cache (used when locking a profile or between test cases).
 */
export function clearLearningPersonalizationCache(): void {
  loadedProfileKey = null
  fallbackOverrides.value = {}
}

// Track active profile reactively so switching or locking profiles immediately
// isolates preferences without waiting for a remount.
let watcherBound = false
function ensureProfileWatcher(): void {
  if (watcherBound) return
  watcherBound = true
  const profiles = useProfiles()
  const profileSource = computed(
    () => profiles.activeProfileId?.value ?? profiles.activeProfile?.value?.id ?? getProfileSessionToken() ?? null,
  )
  watch(profileSource, (next) => {
    syncFallbackToProfile(next)
  }, { immediate: true })
}

// Cached `useSetting` bindings (created lazily on first composable call so unit
// tests can mock `useSettings` before calling `useLearningPersonalization()`).
type SettingHandle<T> = ReturnType<typeof useSetting<T>>
let settingHandles: Record<LearningSettingKey, SettingHandle<unknown>> | null = null

function getHandles(): Record<LearningSettingKey, SettingHandle<unknown>> {
  if (settingHandles) return settingHandles
  const handles = {} as Record<LearningSettingKey, SettingHandle<unknown>>
  for (const key of Object.values(LEARNING_SETTING_KEYS)) {
    handles[key] = useSetting<unknown>(key)
  }
  settingHandles = handles
  return handles
}

/** Reset lazy handles for tests that swap `useSettings` mocks between suites. */
export function resetLearningPersonalizationHandles(): void {
  settingHandles = null
  watcherBound = false
  clearLearningPersonalizationCache()
}

export const READER_FONT_SCALE_CSS: Record<ReaderFontScale, string> = {
  compact: '0.9375rem',
  default: '1rem',
  large: '1.125rem',
  xlarge: '1.25rem',
}

export const READER_LINE_HEIGHT_CSS: Record<ReaderLineHeight, string> = {
  tight: '1.5',
  comfortable: '1.7',
  relaxed: '1.95',
}

export const READER_MEASURE_CSS: Record<ReaderMeasure, string> = {
  narrow: '56ch',
  medium: '68ch',
  wide: '82ch',
}

export const READER_FONT_FAMILY_CSS: Record<ReaderFontFamily, string> = {
  sans: 'var(--font-sans, Inter, system-ui, -apple-system, sans-serif)',
  serif: 'Georgia, Cambria, "Times New Roman", Times, serif',
  mono: 'var(--font-mono, "JetBrains Mono", ui-monospace, SFMono-Regular, monospace)',
}

const READING_FOCUS_KEYS: readonly LearningSettingKey[] = [
  LEARNING_SETTING_KEYS.READER_FONT_SCALE,
  LEARNING_SETTING_KEYS.READER_LINE_HEIGHT,
  LEARNING_SETTING_KEYS.READER_MEASURE,
  LEARNING_SETTING_KEYS.READER_FONT_FAMILY,
  LEARNING_SETTING_KEYS.FOCUS_MODE,
  LEARNING_SETTING_KEYS.FOCUS_AUTO_HIDE_CHROME,
  LEARNING_SETTING_KEYS.FOCUS_DIM_DISTRACTIONS,
  LEARNING_SETTING_KEYS.FOCUS_SESSION_MINUTES,
]

const PLANNER_KEYS: readonly LearningSettingKey[] = [
  LEARNING_SETTING_KEYS.PLANNER_DAILY_GOAL_MINUTES,
  LEARNING_SETTING_KEYS.PLANNER_STUDY_DAYS,
  LEARNING_SETTING_KEYS.PLANNER_PACE,
]

const REVISION_KEYS: readonly LearningSettingKey[] = [
  LEARNING_SETTING_KEYS.REVISION_CADENCE,
  LEARNING_SETTING_KEYS.REVISION_DAILY_LIMIT,
  LEARNING_SETTING_KEYS.REVISION_AUTO_PROMPT,
]

const ANALYTICS_KEYS: readonly LearningSettingKey[] = [
  LEARNING_SETTING_KEYS.ANALYTICS_WINDOW_DAYS,
  LEARNING_SETTING_KEYS.ANALYTICS_SHOW_PACE,
  LEARNING_SETTING_KEYS.ANALYTICS_SHOW_RETENTION,
]

export function useLearningPersonalization() {
  ensureProfileWatcher()
  const { byKey } = useSettings()
  const handles = getHandles()

  function ensureCurrentProfile(): string | null {
    const profileKey = resolveProfileScopeKey()
    syncFallbackToProfile(profileKey)
    return profileKey
  }

  function readRaw(key: LearningSettingKey): unknown {
    ensureCurrentProfile()
    if (byKey.value.has(key)) {
      return handles[key].ref.value
    }
    return fallbackOverrides.value[key]
  }

  async function writeValue(key: LearningSettingKey, value: unknown): Promise<void> {
    const profileKey = ensureCurrentProfile()
    if (byKey.value.has(key)) {
      await handles[key].set(value)
      return
    }
    const next: FallbackBucket = { ...fallbackOverrides.value, [key]: value }
    fallbackOverrides.value = next
    if (profileKey) {
      writeStorageBucket(profileKey, next)
    }
  }

  async function resetKeys(keys: readonly LearningSettingKey[]): Promise<void> {
    const profileKey = ensureCurrentProfile()
    const next: FallbackBucket = { ...fallbackOverrides.value }
    let touchedFallback = false
    for (const key of keys) {
      if (byKey.value.has(key)) {
        await handles[key].reset()
      } else if (key in next) {
        delete next[key]
        touchedFallback = true
      }
    }
    if (touchedFallback) {
      fallbackOverrides.value = next
      if (profileKey) {
        writeStorageBucket(profileKey, next)
      }
    }
  }

  const readerFontScale = computed<ReaderFontScale>(() =>
    narrowReaderFontScale(readRaw(LEARNING_SETTING_KEYS.READER_FONT_SCALE)),
  )
  const readerLineHeight = computed<ReaderLineHeight>(() =>
    narrowReaderLineHeight(readRaw(LEARNING_SETTING_KEYS.READER_LINE_HEIGHT)),
  )
  const readerMeasure = computed<ReaderMeasure>(() =>
    narrowReaderMeasure(readRaw(LEARNING_SETTING_KEYS.READER_MEASURE)),
  )
  const readerFontFamily = computed<ReaderFontFamily>(() =>
    narrowReaderFontFamily(readRaw(LEARNING_SETTING_KEYS.READER_FONT_FAMILY)),
  )
  const focusMode = computed<boolean>(() =>
    narrowBoolean(readRaw(LEARNING_SETTING_KEYS.FOCUS_MODE), DEFAULT_LEARNING_PERSONALIZATION.focusMode),
  )
  const focusAutoHideChrome = computed<boolean>(() =>
    narrowBoolean(readRaw(LEARNING_SETTING_KEYS.FOCUS_AUTO_HIDE_CHROME), DEFAULT_LEARNING_PERSONALIZATION.focusAutoHideChrome),
  )
  const focusDimDistractions = computed<boolean>(() =>
    narrowBoolean(readRaw(LEARNING_SETTING_KEYS.FOCUS_DIM_DISTRACTIONS), DEFAULT_LEARNING_PERSONALIZATION.focusDimDistractions),
  )
  const focusSessionMinutes = computed<FocusSessionMinutes>(() =>
    narrowFocusSessionMinutes(readRaw(LEARNING_SETTING_KEYS.FOCUS_SESSION_MINUTES)),
  )

  const plannerDailyGoalMinutes = computed<number>(() =>
    narrowPlannerDailyGoal(readRaw(LEARNING_SETTING_KEYS.PLANNER_DAILY_GOAL_MINUTES)),
  )
  const plannerStudyDays = computed<StudyDay[]>(() =>
    narrowStudyDays(readRaw(LEARNING_SETTING_KEYS.PLANNER_STUDY_DAYS)),
  )
  const plannerPace = computed<StudyPace>(() =>
    narrowStudyPace(readRaw(LEARNING_SETTING_KEYS.PLANNER_PACE)),
  )

  const revisionCadence = computed<RevisionCadence>(() =>
    narrowRevisionCadence(readRaw(LEARNING_SETTING_KEYS.REVISION_CADENCE)),
  )
  const revisionDailyLimit = computed<number>(() =>
    narrowRevisionDailyLimit(readRaw(LEARNING_SETTING_KEYS.REVISION_DAILY_LIMIT)),
  )
  const revisionAutoPrompt = computed<boolean>(() =>
    narrowBoolean(readRaw(LEARNING_SETTING_KEYS.REVISION_AUTO_PROMPT), DEFAULT_LEARNING_PERSONALIZATION.revisionAutoPrompt),
  )

  const analyticsWindowDays = computed<AnalyticsWindowDays>(() =>
    narrowAnalyticsWindowDays(readRaw(LEARNING_SETTING_KEYS.ANALYTICS_WINDOW_DAYS)),
  )
  const analyticsShowPace = computed<boolean>(() =>
    narrowBoolean(readRaw(LEARNING_SETTING_KEYS.ANALYTICS_SHOW_PACE), DEFAULT_LEARNING_PERSONALIZATION.analyticsShowPace),
  )
  const analyticsShowRetention = computed<boolean>(() =>
    narrowBoolean(readRaw(LEARNING_SETTING_KEYS.ANALYTICS_SHOW_RETENTION), DEFAULT_LEARNING_PERSONALIZATION.analyticsShowRetention),
  )

  const state = computed<LearningPersonalizationState>(() => ({
    readerFontScale: readerFontScale.value,
    readerLineHeight: readerLineHeight.value,
    readerMeasure: readerMeasure.value,
    readerFontFamily: readerFontFamily.value,
    focusMode: focusMode.value,
    focusAutoHideChrome: focusAutoHideChrome.value,
    focusDimDistractions: focusDimDistractions.value,
    focusSessionMinutes: focusSessionMinutes.value,
    plannerDailyGoalMinutes: plannerDailyGoalMinutes.value,
    plannerStudyDays: plannerStudyDays.value,
    plannerPace: plannerPace.value,
    revisionCadence: revisionCadence.value,
    revisionDailyLimit: revisionDailyLimit.value,
    revisionAutoPrompt: revisionAutoPrompt.value,
    analyticsWindowDays: analyticsWindowDays.value,
    analyticsShowPace: analyticsShowPace.value,
    analyticsShowRetention: analyticsShowRetention.value,
  }))

  const readerCssVars = computed<Record<string, string>>(() => ({
    '--reader-font-size': READER_FONT_SCALE_CSS[readerFontScale.value],
    '--reader-line-height': READER_LINE_HEIGHT_CSS[readerLineHeight.value],
    '--reader-measure': READER_MEASURE_CSS[readerMeasure.value],
    '--reader-font-family': READER_FONT_FAMILY_CSS[readerFontFamily.value],
  }))

  const isReadingFocusModified = computed(() =>
    readerFontScale.value !== DEFAULT_LEARNING_PERSONALIZATION.readerFontScale ||
    readerLineHeight.value !== DEFAULT_LEARNING_PERSONALIZATION.readerLineHeight ||
    readerMeasure.value !== DEFAULT_LEARNING_PERSONALIZATION.readerMeasure ||
    readerFontFamily.value !== DEFAULT_LEARNING_PERSONALIZATION.readerFontFamily ||
    focusMode.value !== DEFAULT_LEARNING_PERSONALIZATION.focusMode ||
    focusAutoHideChrome.value !== DEFAULT_LEARNING_PERSONALIZATION.focusAutoHideChrome ||
    focusDimDistractions.value !== DEFAULT_LEARNING_PERSONALIZATION.focusDimDistractions ||
    focusSessionMinutes.value !== DEFAULT_LEARNING_PERSONALIZATION.focusSessionMinutes,
  )

  const isPlannerModified = computed(() =>
    plannerDailyGoalMinutes.value !== DEFAULT_LEARNING_PERSONALIZATION.plannerDailyGoalMinutes ||
    plannerPace.value !== DEFAULT_LEARNING_PERSONALIZATION.plannerPace ||
    plannerStudyDays.value.join(',') !== DEFAULT_LEARNING_PERSONALIZATION.plannerStudyDays.join(','),
  )

  const isRevisionModified = computed(() =>
    revisionCadence.value !== DEFAULT_LEARNING_PERSONALIZATION.revisionCadence ||
    revisionDailyLimit.value !== DEFAULT_LEARNING_PERSONALIZATION.revisionDailyLimit ||
    revisionAutoPrompt.value !== DEFAULT_LEARNING_PERSONALIZATION.revisionAutoPrompt,
  )

  const isAnalyticsModified = computed(() =>
    analyticsWindowDays.value !== DEFAULT_LEARNING_PERSONALIZATION.analyticsWindowDays ||
    analyticsShowPace.value !== DEFAULT_LEARNING_PERSONALIZATION.analyticsShowPace ||
    analyticsShowRetention.value !== DEFAULT_LEARNING_PERSONALIZATION.analyticsShowRetention,
  )

  return {
    state,
    readerCssVars,
    readerFontScale,
    readerLineHeight,
    readerMeasure,
    readerFontFamily,
    focusMode,
    focusAutoHideChrome,
    focusDimDistractions,
    focusSessionMinutes,
    plannerDailyGoalMinutes,
    plannerStudyDays,
    plannerPace,
    revisionCadence,
    revisionDailyLimit,
    revisionAutoPrompt,
    analyticsWindowDays,
    analyticsShowPace,
    analyticsShowRetention,

    isReadingFocusModified,
    isPlannerModified,
    isRevisionModified,
    isAnalyticsModified,

    setReaderFontScale: (v: ReaderFontScale) => writeValue(LEARNING_SETTING_KEYS.READER_FONT_SCALE, narrowReaderFontScale(v)),
    setReaderLineHeight: (v: ReaderLineHeight) => writeValue(LEARNING_SETTING_KEYS.READER_LINE_HEIGHT, narrowReaderLineHeight(v)),
    setReaderMeasure: (v: ReaderMeasure) => writeValue(LEARNING_SETTING_KEYS.READER_MEASURE, narrowReaderMeasure(v)),
    setReaderFontFamily: (v: ReaderFontFamily) => writeValue(LEARNING_SETTING_KEYS.READER_FONT_FAMILY, narrowReaderFontFamily(v)),
    setFocusMode: (v: boolean) => writeValue(LEARNING_SETTING_KEYS.FOCUS_MODE, Boolean(v)),
    setFocusAutoHideChrome: (v: boolean) => writeValue(LEARNING_SETTING_KEYS.FOCUS_AUTO_HIDE_CHROME, Boolean(v)),
    setFocusDimDistractions: (v: boolean) => writeValue(LEARNING_SETTING_KEYS.FOCUS_DIM_DISTRACTIONS, Boolean(v)),
    setFocusSessionMinutes: (v: FocusSessionMinutes) => writeValue(LEARNING_SETTING_KEYS.FOCUS_SESSION_MINUTES, narrowFocusSessionMinutes(v)),
    setPlannerDailyGoalMinutes: (v: number) => writeValue(LEARNING_SETTING_KEYS.PLANNER_DAILY_GOAL_MINUTES, narrowPlannerDailyGoal(v)),
    setPlannerStudyDays: (v: StudyDay[]) => writeValue(LEARNING_SETTING_KEYS.PLANNER_STUDY_DAYS, narrowStudyDays(v)),
    setPlannerPace: (v: StudyPace) => writeValue(LEARNING_SETTING_KEYS.PLANNER_PACE, narrowStudyPace(v)),
    setRevisionCadence: (v: RevisionCadence) => writeValue(LEARNING_SETTING_KEYS.REVISION_CADENCE, narrowRevisionCadence(v)),
    setRevisionDailyLimit: (v: number) => writeValue(LEARNING_SETTING_KEYS.REVISION_DAILY_LIMIT, narrowRevisionDailyLimit(v)),
    setRevisionAutoPrompt: (v: boolean) => writeValue(LEARNING_SETTING_KEYS.REVISION_AUTO_PROMPT, Boolean(v)),
    setAnalyticsWindowDays: (v: AnalyticsWindowDays) => writeValue(LEARNING_SETTING_KEYS.ANALYTICS_WINDOW_DAYS, narrowAnalyticsWindowDays(v)),
    setAnalyticsShowPace: (v: boolean) => writeValue(LEARNING_SETTING_KEYS.ANALYTICS_SHOW_PACE, Boolean(v)),
    setAnalyticsShowRetention: (v: boolean) => writeValue(LEARNING_SETTING_KEYS.ANALYTICS_SHOW_RETENTION, Boolean(v)),

    resetReadingFocus: () => resetKeys(READING_FOCUS_KEYS),
    resetPlanner: () => resetKeys(PLANNER_KEYS),
    resetRevision: () => resetKeys(REVISION_KEYS),
    resetAnalytics: () => resetKeys(ANALYTICS_KEYS),
    resetAll: () => resetKeys(Object.values(LEARNING_SETTING_KEYS)),
  }
}

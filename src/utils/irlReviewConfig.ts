import type {
  IrlCompletionRule,
  IrlReviewConfig,
  IrlRubricCriterion,
  IrlRubricLevel,
} from '@/types'

export const IRL_REVIEW_PLUGIN_ID =
  'did:peer:4zQmWJsTd59GJNhbQtse6XtcUU8wqS4BgQ2f4axw3P1GGw2G#irl-review'

export const IRL_REVIEW_CONFIG_FORMAT_VERSION = 1
export const DEFAULT_IRL_MAX_FILE_BYTES = 20 * 1024 * 1024
export const MAX_IRL_FILE_BYTES = 20 * 1024 * 1024
export const DEFAULT_IRL_MAX_FILES = 5
export const MAX_IRL_FILES = 20
export const DEFAULT_IRL_PASS_SCORE = 0.6

export function createDefaultIrlRubricCriterion(index = 1): IrlRubricCriterion {
  const id = `criterion-${index}`
  return {
    id,
    title: '',
    description: '',
    weight: 1,
    levels: [
      { id: `${id}-meets`, label: 'Meets expectations', description: '', score: 1 },
      { id: `${id}-revising`, label: 'Needs revision', description: '', score: 0.5 },
    ],
  }
}

export function createDefaultIrlReviewConfig(): IrlReviewConfig {
  return {
    format_version: IRL_REVIEW_CONFIG_FORMAT_VERSION,
    prompt: '',
    accept: 'image/*,application/pdf',
    max_file_bytes: DEFAULT_IRL_MAX_FILE_BYTES,
    max_files: DEFAULT_IRL_MAX_FILES,
    rubric: [createDefaultIrlRubricCriterion(1)],
    completion_rule: 'released_passing',
    pass_score: DEFAULT_IRL_PASS_SCORE,
    due_at: null,
    cutoff_at: null,
    max_attempts: null,
    default_skills: [],
  }
}

function normalizeCompletionRule(value: unknown): IrlCompletionRule {
  return value === 'submission' ? 'submission' : 'released_passing'
}

function normalizeLevel(raw: unknown, fallbackIndex: number): IrlRubricLevel {
  const obj = raw && typeof raw === 'object' ? (raw as Record<string, unknown>) : {}
  const score = typeof obj.score === 'number' && Number.isFinite(obj.score) ? obj.score : 0
  return {
    id: typeof obj.id === 'string' && obj.id.trim() ? obj.id : `level-${fallbackIndex + 1}`,
    label: typeof obj.label === 'string' ? obj.label : '',
    description: typeof obj.description === 'string' ? obj.description : '',
    score: Math.min(1, Math.max(0, score)),
  }
}

function normalizeCriterion(raw: unknown, fallbackIndex: number): IrlRubricCriterion {
  const obj = raw && typeof raw === 'object' ? (raw as Record<string, unknown>) : {}
  const weight = typeof obj.weight === 'number' && Number.isFinite(obj.weight) && obj.weight > 0
    ? obj.weight
    : 1
  const rawLevels = Array.isArray(obj.levels) ? obj.levels : []
  return {
    id: typeof obj.id === 'string' && obj.id.trim() ? obj.id : `criterion-${fallbackIndex + 1}`,
    title: typeof obj.title === 'string' ? obj.title : '',
    description: typeof obj.description === 'string' ? obj.description : '',
    weight,
    levels: rawLevels.length > 0
      ? rawLevels.map((lvl, idx) => normalizeLevel(lvl, idx))
      : createDefaultIrlRubricCriterion(fallbackIndex + 1).levels,
  }
}

export function parseIrlReviewConfig(raw: string | null | undefined): IrlReviewConfig {
  const defaults = createDefaultIrlReviewConfig()
  if (!raw || !raw.trim()) return defaults
  try {
    const parsed = JSON.parse(raw)
    if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return defaults
    const obj = parsed as Record<string, unknown>
    const maxFileBytes =
      typeof obj.max_file_bytes === 'number' && Number.isFinite(obj.max_file_bytes) && obj.max_file_bytes > 0
        ? Math.min(MAX_IRL_FILE_BYTES, Math.round(obj.max_file_bytes))
        : defaults.max_file_bytes
    const maxFiles =
      typeof obj.max_files === 'number' && Number.isFinite(obj.max_files) && obj.max_files >= 1
        ? Math.min(MAX_IRL_FILES, Math.round(obj.max_files))
        : defaults.max_files
    const passScore =
      typeof obj.pass_score === 'number' && Number.isFinite(obj.pass_score)
        ? Math.min(1, Math.max(0, obj.pass_score))
        : defaults.pass_score
    const maxAttempts =
      typeof obj.max_attempts === 'number' && Number.isInteger(obj.max_attempts) && obj.max_attempts >= 1
        ? obj.max_attempts
        : null
    const rubric = Array.isArray(obj.rubric)
      ? obj.rubric.map((item, idx) => normalizeCriterion(item, idx))
      : defaults.rubric
    const defaultSkills = Array.isArray(obj.default_skills)
      ? obj.default_skills.filter((s): s is string => typeof s === 'string' && s.trim().length > 0)
      : []

    return {
      format_version: IRL_REVIEW_CONFIG_FORMAT_VERSION,
      prompt: typeof obj.prompt === 'string' ? obj.prompt : '',
      accept: typeof obj.accept === 'string' && obj.accept.trim() ? obj.accept : defaults.accept,
      max_file_bytes: maxFileBytes,
      max_files: maxFiles,
      rubric,
      completion_rule: normalizeCompletionRule(obj.completion_rule),
      pass_score: passScore,
      due_at: typeof obj.due_at === 'string' && obj.due_at.trim() ? obj.due_at.trim() : null,
      cutoff_at: typeof obj.cutoff_at === 'string' && obj.cutoff_at.trim() ? obj.cutoff_at.trim() : null,
      max_attempts: maxAttempts,
      default_skills: defaultSkills,
    }
  } catch {
    return defaults
  }
}

export function serializeIrlReviewConfig(config: IrlReviewConfig): string {
  const normalized: IrlReviewConfig = {
    format_version: IRL_REVIEW_CONFIG_FORMAT_VERSION,
    prompt: config.prompt,
    accept: config.accept.trim() || '*/*',
    max_file_bytes: config.max_file_bytes,
    max_files: config.max_files,
    rubric: config.rubric.map(c => ({
      id: c.id.trim(),
      title: c.title,
      description: c.description,
      weight: c.weight,
      levels: c.levels.map(l => ({
        id: l.id.trim(),
        label: l.label,
        description: l.description,
        score: l.score,
      })),
    })),
    completion_rule: config.completion_rule,
    pass_score: config.pass_score,
    due_at: config.due_at && config.due_at.trim() ? config.due_at.trim() : null,
    cutoff_at: config.cutoff_at && config.cutoff_at.trim() ? config.cutoff_at.trim() : null,
    max_attempts: config.max_attempts != null && config.max_attempts >= 1 ? Math.round(config.max_attempts) : null,
    default_skills: config.default_skills.map(s => s.trim()).filter(Boolean),
  }
  return JSON.stringify(normalized, null, 2)
}

// Chrono accepts explicit offsets, fractional seconds and leap seconds.
function deadline(value: string | null): { second: number; nanos: number } | null {
  const match = /^(\d{4}-\d{2}-\d{2})[t ]([01]\d|2[0-3]):([0-5]\d):([0-5]\d|60)(?:\.(\d+))?(z|[+-](?:[01]\d|2[0-3]):[0-5]\d)$/i.exec(value?.trim() ?? '')
  if (!match) return null
  const [, day, hour, minute, second, fraction = '', zone = ''] = match
  const midnight = new Date(day + 'T00:00:00Z')
  if (!Number.isFinite(midnight.getTime()) || midnight.toISOString().slice(0, 10) !== day) return null
  const clockSecond = second === '60' ? '59' : second
  return {
    second: Date.parse(day + 'T' + hour + ':' + minute + ':' + clockSecond + zone.toUpperCase()) / 1000,
    nanos: Number(fraction.slice(0, 9).padEnd(9, '0')) + (second === '60' ? 1e9 : 0),
  }
}

export function validateIrlReviewConfig(config: IrlReviewConfig): string[] {
  const errors: string[] = []
  if (!config.prompt.trim()) {
    errors.push('instructor.editors.irlReview.validation.promptRequired')
  }
  if (!Number.isFinite(config.max_file_bytes) || config.max_file_bytes < 1 || config.max_file_bytes > MAX_IRL_FILE_BYTES) {
    errors.push('instructor.editors.irlReview.validation.maxFileBytesRange')
  }
  if (!Number.isInteger(config.max_files) || config.max_files < 1 || config.max_files > MAX_IRL_FILES) {
    errors.push('instructor.editors.irlReview.validation.maxFilesRange')
  }
  if (!Number.isFinite(config.pass_score) || config.pass_score < 0 || config.pass_score > 1) {
    errors.push('instructor.editors.irlReview.validation.passScoreRange')
  }
  if (config.max_attempts !== null && (!Number.isInteger(config.max_attempts) || config.max_attempts < 1)) {
    errors.push('instructor.editors.irlReview.validation.maxAttemptsRange')
  }
  const due = deadline(config.due_at)
  const cutoff = deadline(config.cutoff_at)
  if (config.due_at?.trim() && !due) {
    errors.push('instructor.editors.irlReview.validation.invalidDueDate')
  }
  if (config.cutoff_at?.trim() && !cutoff) {
    errors.push('instructor.editors.irlReview.validation.invalidCutoffDate')
  }
  if (due && cutoff && (cutoff.second < due.second || (cutoff.second === due.second && cutoff.nanos < due.nanos))) {
    errors.push('instructor.editors.irlReview.validation.cutoffBeforeDue')
  }
  for (const criterion of config.rubric) {
    if (!criterion.title.trim()) {
      errors.push('instructor.editors.irlReview.validation.criterionTitleRequired')
      break
    }
    if (!Number.isFinite(criterion.weight) || criterion.weight <= 0) {
      errors.push('instructor.editors.irlReview.validation.criterionWeightPositive')
      break
    }
    if (!criterion.levels.length || criterion.levels.some(l => !l.label.trim())) {
      errors.push('instructor.editors.irlReview.validation.levelLabelRequired')
      break
    }
  }
  return errors
}

export function computeRubricScore(
  rubric: IrlRubricCriterion[],
  selectedLevels: Record<string, string>,
): number | null {
  if (!rubric.length) return null
  let weightedSum = 0
  let totalWeight = 0
  for (const criterion of rubric) {
    const levelId = selectedLevels[criterion.id]
    if (!levelId) return null
    const level = criterion.levels.find(l => l.id === levelId)
    if (!level) return null
    weightedSum += level.score * criterion.weight
    totalWeight += criterion.weight
  }
  if (totalWeight <= 0) return null
  return weightedSum / totalWeight
}

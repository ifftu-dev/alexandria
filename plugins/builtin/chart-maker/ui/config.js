// The lesson configuration an author saves, and the settings the screens use.
//
// Stored shape (every field optional; the grader reads the same names):
//   functions      starting expressions (up to MAX_FUNCTIONS; 1 in a basic target challenge)
//   x_min/x_max    the x range: the chart's view, and the range a challenge is graded across
//   y_min/y_max    the y range of the chart's view (and 3D / 2D implicit grading range)
//   z_min/z_max    the z range of a 3D chart view (and 3D implicit grading range)
//   angle          'rad' or 'deg'; a challenge is graded in this unit
//   mode           starting calculator mode: 'normal' | 'scientific' | '3d'
//   mode_lock      'normal' | 'scientific' | '3d' keeps the learner in that mode
//   challenge_type 'match' | 'match3d' | 'sliders' | 'points'
//   target         the challenge's target expression; absent in an explorer
//   template       parameterised expression for a 'sliders' challenge (e.g. 'a*sin(b*x)+c')
//   sliders        initial slider specs: [{ name, value, min, max, step }]
//   target_sliders expected slider values for a 'sliders' challenge: { a: 2, b: 1 }
//   target_points  points the learner's graph must pass through: [[x,y], ...] or [[x,y,z], ...]
//   tolerance      optional numeric grading tolerance
//   locked_rows    0-based row indices shown read-only to the learner
//   hidden_rows    0-based row indices compiled as hidden helpers (e.g. definitions)

import { DEFAULT_X_RANGE } from './chart.js'

export const MAX_FUNCTIONS = 32
const VALID_MODES = new Set(['normal', 'scientific', '3d'])
const VALID_CHALLENGES = new Set(['match', 'match3d', 'sliders', 'points'])

/** [min, max] when both are finite numbers and min < max, else null. */
function bounds(min, max) {
  if (typeof min !== 'number' || typeof max !== 'number') return null
  return Number.isFinite(min) && Number.isFinite(max) && min < max ? [min, max] : null
}

function readSliders(raw) {
  if (!Array.isArray(raw)) return []
  const out = []
  for (const s of raw) {
    if (!s || typeof s !== 'object') continue
    const name = typeof s.name === 'string' ? s.name.trim() : ''
    if (!/^[a-zA-Z]$/.test(name)) continue
    const value = typeof s.value === 'number' && Number.isFinite(s.value) ? s.value : 1
    const min = typeof s.min === 'number' && Number.isFinite(s.min) ? s.min : -10
    const max = typeof s.max === 'number' && Number.isFinite(s.max) ? s.max : 10
    const step = typeof s.step === 'number' && Number.isFinite(s.step) && s.step > 0 ? s.step : 0.05
    if (min < max) out.push({ name, value, min, max, step })
  }
  return out
}

function readTargetSliders(raw) {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) return null
  const out = {}
  let count = 0
  for (const [k, v] of Object.entries(raw)) {
    if (/^[a-zA-Z]$/.test(k) && typeof v === 'number' && Number.isFinite(v)) {
      out[k] = v
      count++
    }
  }
  return count ? out : null
}

function readTargetPoints(raw) {
  if (!Array.isArray(raw)) return []
  const out = []
  for (const pt of raw) {
    if (!Array.isArray(pt) || (pt.length !== 2 && pt.length !== 3)) continue
    if (pt.every((n) => typeof n === 'number' && Number.isFinite(n))) out.push([...pt])
  }
  return out
}

function readIndexList(raw) {
  if (!Array.isArray(raw)) return []
  return [...new Set(raw.filter((n) => Number.isInteger(n) && n >= 0))].sort((a, b) => a - b)
}

/** Settings from a stored configuration; anything unusable falls back to its default. */
export function readConfig(content) {
  const c = content && typeof content === 'object' && !Array.isArray(content) ? content : {}
  const target = typeof c.target === 'string' ? c.target.trim() : ''
  const template = typeof c.template === 'string' ? c.template.trim() : ''
  const targetSliders = readTargetSliders(c.target_sliders)
  const targetPoints = readTargetPoints(c.target_points)
  const lockedRows = readIndexList(c.locked_rows)
  const hiddenRows = readIndexList(c.hidden_rows)
  const sliders = readSliders(c.sliders)

  const mode = VALID_MODES.has(c.mode) ? c.mode : null
  const lockedMode = VALID_MODES.has(c.mode_lock) ? c.mode_lock : null

  let challengeType = VALID_CHALLENGES.has(c.challenge_type) ? c.challenge_type : null
  if (!challengeType) {
    if (targetSliders && (template || target)) challengeType = 'sliders'
    else if (targetPoints.length) challengeType = 'points'
    else if (target) challengeType = mode === '3d' || lockedMode === '3d' ? 'match3d' : 'match'
  }

  const singleRowChallenge =
    (challengeType === 'match' || challengeType === 'match3d' || challengeType === 'points') &&
    lockedRows.length === 0 &&
    hiddenRows.length === 0

  const functions = (Array.isArray(c.functions) ? c.functions : [])
    .filter((f) => typeof f === 'string' && f.trim())
    .slice(0, singleRowChallenge ? 1 : MAX_FUNCTIONS)

  const tolerance =
    typeof c.tolerance === 'number' && Number.isFinite(c.tolerance) && c.tolerance > 0 ? c.tolerance : null

  return {
    functions,
    x: bounds(c.x_min, c.x_max),
    y: bounds(c.y_min, c.y_max),
    z: bounds(c.z_min, c.z_max),
    angle: c.angle === 'deg' ? 'deg' : 'rad',
    mode,
    lockedMode,
    modeLock: lockedMode === 'normal',
    challengeType,
    target,
    template,
    sliders,
    targetSliders,
    targetPoints,
    tolerance,
    lockedRows,
    hiddenRows,
  }
}

/** The configuration to store for `settings`, with only the fields that are set. */
export function writeConfig(settings) {
  const target = (settings.target ?? '').trim()
  const template = (settings.template ?? '').trim()
  const lockedRows = readIndexList(settings.lockedRows)
  const hiddenRows = readIndexList(settings.hiddenRows)
  const challengeType = VALID_CHALLENGES.has(settings.challengeType) ? settings.challengeType : null
  const singleRowChallenge =
    (Boolean(target) || challengeType === 'points') &&
    challengeType !== 'sliders' &&
    lockedRows.length === 0 &&
    hiddenRows.length === 0

  const functions = (settings.functions ?? [])
    .map((f) => f.trim())
    .filter(Boolean)
    .slice(0, singleRowChallenge ? 1 : MAX_FUNCTIONS)

  const config = {}
  if (functions.length) config.functions = functions
  if (settings.x) [config.x_min, config.x_max] = settings.x
  if (settings.y) [config.y_min, config.y_max] = settings.y
  if (settings.z) [config.z_min, config.z_max] = settings.z
  config.angle = settings.angle === 'deg' ? 'deg' : 'rad'
  if (VALID_MODES.has(settings.mode) && settings.mode !== 'normal') config.mode = settings.mode
  if (VALID_MODES.has(settings.lockedMode)) config.mode_lock = settings.lockedMode
  else if (settings.modeLock) config.mode_lock = 'normal'
  if (challengeType && !(challengeType === 'match' && target && !settings.explicitChallengeType)) {
    config.challenge_type = challengeType
  }
  if (target) config.target = target
  if (template) config.template = template
  if (settings.sliders?.length) config.sliders = settings.sliders
  if (settings.targetSliders && Object.keys(settings.targetSliders).length) {
    config.target_sliders = settings.targetSliders
  }
  if (settings.targetPoints?.length) config.target_points = settings.targetPoints
  if (typeof settings.tolerance === 'number' && Number.isFinite(settings.tolerance) && settings.tolerance > 0) {
    config.tolerance = settings.tolerance
  }
  if (lockedRows.length) config.locked_rows = lockedRows
  if (hiddenRows.length) config.hidden_rows = hiddenRows
  return config
}

/**
 * Chart options for the settings' ranges: a fixed view when y is set (x then
 * defaults to the chart's usual range), or the x range to frame across.
 */
export function viewOptions({ x, y }) {
  if (y) {
    const [xMin, xMax] = x ?? [DEFAULT_X_RANGE.xMin, DEFAULT_X_RANGE.xMax]
    return { view: { xMin, xMax, yMin: y[0], yMax: y[1] } }
  }
  return x ? { xRange: { xMin: x[0], xMax: x[1] } } : {}
}

/** 3D bounding-cube options from settings ranges. */
export function bounds3dOptions({ x, y, z }) {
  return {
    xMin: x ? x[0] : -5,
    xMax: x ? x[1] : 5,
    yMin: y ? y[0] : -5,
    yMax: y ? y[1] : 5,
    zMin: z ? z[0] : -5,
    zMax: z ? z[1] : 5,
  }
}

/** Parse a comma/semicolon-separated list of points like "(0, 1), (2, 5)" or "(0,0,1); (1,1,2)". */
export function parseTargetPointsText(text) {
  const s = (text ?? '').trim()
  if (!s) return { ok: true, points: [] }
  const matches = [...s.matchAll(/\(([^()]+)\)/g)]
  if (!matches.length) return { ok: false, error: 'Write points like (0, 1), (2, 5) or (0, 0, 1).' }
  const stripped = s.replace(/\([^()]+\)/g, '').replace(/[\s,;]+/g, '')
  if (stripped.length) return { ok: false, error: 'Write points inside parentheses separated by commas.' }
  const points = []
  let dim = null
  for (const m of matches) {
    const nums = m[1].split(',').map((p) => Number(p.trim().replace(/−/g, '-')))
    if ((nums.length !== 2 && nums.length !== 3) || !nums.every(Number.isFinite)) {
      return { ok: false, error: 'Each point needs 2 or 3 numbers, like (1, 2).' }
    }
    if (dim !== null && dim !== nums.length) {
      return { ok: false, error: 'All target points must have the same number of coordinates.' }
    }
    dim = nums.length
    points.push(nums)
  }
  return { ok: true, points }
}

/** Format target points array back into editable text. */
export function formatTargetPoints(points) {
  if (!points?.length) return ''
  return points.map((p) => `(${p.join(', ')})`).join(', ')
}

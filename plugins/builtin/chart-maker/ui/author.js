// The author editor: the lesson settings form beside a live preview chart.
//
// mountAuthor(doc, { alex, settings, draw }) fills the form in index.html from
// `settings` (readConfig's shape) and, on every valid edit, sends the whole
// configuration to the host as `author_config`; the host saves it with the
// lesson. An edit that leaves an expression or a range unusable is shown
// under its field and not sent. `draw(...)` previews the compiled expressions,
// target, target points and ranges on the 2D or 3D chart.

import { compile, compileSystem } from './expr.js'
import { formatTargetPoints, parseTargetPointsText, writeConfig } from './config.js'

const AXES = [
  ['x', 'x_min', 'x_max'],
  ['y', 'y_min', 'y_max'],
  ['z', 'z_min', 'z_max'],
]

const AUTHOR_ROWS = 4
const capital = (text) => text && text[0].toUpperCase() + text.slice(1)

/** A range field's number: null when empty, NaN when it is not a number. */
function number(text) {
  const value = text.trim().replace(/−/g, '-')
  return value ? Number(value) : null
}

/** Validate an expression using rich compileSystem (with strict 1D compile fallback for clear errors). */
function validateExpr(source, { angle, is3d }) {
  if (!source) return { ok: true, fn: null, item: null }
  if (!is3d) {
    const basic = compile(source, { angle })
    if (basic.ok) return { ok: true, fn: basic.fn, item: { kind: 'explicit', fn: basic.fn } }
    const sys = compileSystem([source], { angle, mode: 'scientific' })
    const row = sys.rows[0]
    if (row?.ok) return { ok: true, fn: row.fn ?? null, item: row }
    // Prefer the friendlier 1D error message when the expression does not use rich syntax
    const usesRich = /[=,<>:{}\[\]θ]|\b(y|z|r|t|u|v|theta|int|deriv|tangent)\b/i.test(source)
    return { ok: false, error: usesRich ? row?.error?.message ?? basic.error.message : basic.error.message }
  }
  const sys = compileSystem([source], { angle, mode: '3d' })
  const row = sys.rows[0]
  if (row?.ok) return { ok: true, fn: row.fn ?? null, item: row }
  return { ok: false, error: row?.error?.message ?? 'Invalid 3D expression' }
}

export function mountAuthor(doc, { alex, settings, draw }) {
  const form = doc.getElementById('author')
  const q = (selector) => form.querySelector(selector)
  const fnInputs = [...form.querySelectorAll('[data-fn]')]
  const target = q('#a-target')
  const challengeSelect = q('#a-challenge-type')
  const templateInput = q('#a-template')
  const pointsInput = q('#a-target-points')
  const modeSelect = q('#a-mode')
  const angleInput = (value) => q(`input[name="a-angle"][value="${value}"]`)
  const boundInput = (name) => q(`[data-bound="${name}"]`)
  let sent = null

  fnInputs.forEach((input, i) => (input.value = settings.functions[i] ?? ''))
  target.value = settings.target
  if (templateInput) templateInput.value = settings.template ?? ''
  if (pointsInput) pointsInput.value = formatTargetPoints(settings.targetPoints)
  if (challengeSelect) challengeSelect.value = settings.challengeType ?? ''
  if (modeSelect) modeSelect.value = settings.mode ?? 'normal'
  angleInput(settings.angle).checked = true
  for (const [axis, low, high] of AXES) {
    const inputLow = boundInput(low)
    const inputHigh = boundInput(high)
    if (!inputLow || !inputHigh) continue
    const range = settings[axis]
    inputLow.value = range ? String(range[0]) : ''
    inputHigh.value = range ? String(range[1]) : ''
  }
  q('#a-lock').checked = settings.modeLock
  form.hidden = false

  function showError(inputs, message) {
    const field = inputs[0]?.closest('.field')
    if (!field) return
    const err = field.querySelector('.err')
    if (err) {
      err.textContent = message
      err.hidden = !message
    }
    for (const input of inputs) input.setAttribute('aria-invalid', String(Boolean(message)))
  }

  /** Reads the form, marks what is unusable, previews it and returns the settings, or null. */
  function read() {
    let ok = true
    const angle = angleInput('deg').checked ? 'deg' : 'rad'
    const selectedChallenge = challengeSelect?.value || ''
    const selectedMode = modeSelect?.value || 'normal'
    const effectiveMode = selectedChallenge === 'match3d' ? '3d' : selectedMode
    const is3d = effectiveMode === '3d'

    const targetField = q('#a-target-field')
    const templateField = q('#a-template-field')
    const pointsField = q('#a-points-field')

    const wantsTarget = selectedChallenge === '' || selectedChallenge === 'match' || selectedChallenge === 'match3d' || selectedChallenge === 'sliders'
    const wantsTemplate = selectedChallenge === 'sliders'
    const wantsPoints = selectedChallenge === 'points'

    if (targetField) targetField.hidden = !wantsTarget
    if (templateField) templateField.hidden = !wantsTemplate
    if (pointsField) pointsField.hidden = !wantsPoints

    const expression = (input) => {
      const source = input.value.trim()
      const res = validateExpr(source, { angle, is3d })
      showError([input], !res.ok ? capital(res.error) : '')
      if (!res.ok) ok = false
      return { source, fn: res.ok ? res.fn : null, item: res.ok ? res.item : null }
    }

    const goal = wantsTarget ? expression(target) : { source: '', fn: null, item: null }
    if (!wantsTarget) showError([target], '')

    let tmpl = { source: '', fn: null, item: null }
    if (wantsTemplate && templateInput) {
      tmpl = expression(templateInput)
      if (!tmpl.source) {
        showError([templateInput], 'Enter a parameterised template expression, e.g. a*sin(b*x)+c.')
        ok = false
      }
    } else if (templateInput) {
      showError([templateInput], '')
    }

    let targetPoints = []
    if (wantsPoints && pointsInput) {
      const parsed = parseTargetPointsText(pointsInput.value)
      if (!parsed.ok) {
        showError([pointsInput], parsed.error)
        ok = false
      } else if (!parsed.points.length) {
        showError([pointsInput], 'Add at least one target point, e.g. (0, 1), (2, 5).')
        ok = false
      } else {
        showError([pointsInput], '')
        targetPoints = parsed.points
      }
    } else if (pointsInput) {
      showError([pointsInput], '')
    }

    const activeChallenge =
      selectedChallenge || (goal.source ? (is3d ? 'match3d' : 'match') : null)
    const singleRow = activeChallenge === 'match' || activeChallenge === 'match3d' || activeChallenge === 'points'
    const shown = singleRow ? 1 : AUTHOR_ROWS
    fnInputs.forEach((input, i) => {
      input.closest('.field').hidden = i >= shown
      if (i >= shown) showError([input], '')
    })
    const functions = fnInputs.slice(0, shown).map(expression)

    const ranges = {}
    for (const [axis, low, high] of AXES) {
      const il = boundInput(low)
      const ih = boundInput(high)
      if (!il || !ih) {
        ranges[axis] = null
        continue
      }
      const inputs = [il, ih]
      const [min, max] = inputs.map((input) => number(input.value))
      let message = ''
      if (min === null && max === null) ranges[axis] = null
      else if (min === null || max === null) message = 'Give both ends, or leave both empty.'
      else if (!Number.isFinite(min) || !Number.isFinite(max)) message = 'Use numbers.'
      else if (min >= max) message = 'The minimum must be less than the maximum.'
      else ranges[axis] = [min, max]
      showError(inputs, message)
      if (message) {
        ok = false
        ranges[axis] = null
      }
    }

    draw({
      functions: functions.map((f) => f.fn),
      items: functions.map((f) => f.item),
      target: goal.fn,
      targetItem: goal.item,
      targetPoints,
      x: ranges.x,
      y: ranges.y,
      z: ranges.z,
      mode: effectiveMode,
    })

    if (!ok) return null
    return {
      functions: functions.map((f) => f.source),
      target: goal.source,
      template: tmpl.source,
      targetPoints,
      challengeType: activeChallenge,
      explicitChallengeType: Boolean(selectedChallenge),
      mode: effectiveMode,
      angle,
      x: ranges.x,
      y: ranges.y,
      z: ranges.z,
      modeLock: q('#a-lock').checked,
    }
  }

  async function onEdit() {
    const next = read()
    if (!next) return
    const config = writeConfig(next)
    const json = JSON.stringify(config)
    if (json === sent) return
    sent = json
    try {
      await alex.emitEvent('author_config', config)
      q('#a-status').textContent = ''
    } catch (err) {
      sent = null
      q('#a-status').textContent = `The settings could not be kept: ${err?.message ?? err}`
    }
  }
  const onSubmit = (event) => event.preventDefault()

  form.addEventListener('input', onEdit)
  form.addEventListener('change', onEdit)
  form.addEventListener('submit', onSubmit)
  read()

  return {
    destroy() {
      form.removeEventListener('input', onEdit)
      form.removeEventListener('change', onEdit)
      form.removeEventListener('submit', onSubmit)
      form.hidden = true
    },
  }
}

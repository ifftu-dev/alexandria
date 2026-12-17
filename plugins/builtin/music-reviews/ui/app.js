// Music Reviews: notes scroll towards a line, each at the height of its pitch.
// The learner sings or plays; a dot on the line shows the pitch the microphone
// hears, and holding it inside a note for long enough scores that note.

import {
  detectPitch,
  noteToMidi,
  freqToMidiFloat,
  midiToName,
  scheduleNotes,
} from './pitch.js'
import {
  isRtlLocale,
  localizeMidi,
  localizeNoteName,
  normalizeLocale,
  t,
} from './i18n.js'

const SCALE = [
  ['C4', 1],
  ['D4', 1],
  ['E4', 1],
  ['F4', 1],
  ['G4', 2],
  ['A4', 1],
  ['G4', 2],
  ['F4', 1],
  ['E4', 2],
  ['D4', 1],
  ['C4', 4],
].map(([name, duration]) => ({ name, duration }))
/** Share of a note the right pitch must be held for it to count. */
const HOLD = 0.45
/** Beats before a note reaches the line that it is treated as up next. */
const LEAD_IN = 0.5
const COUNT_IN = 3
/** The detector's confidence needed before a pitch is judged. */
const CLARITY = 0.78
const SILENCE = 0.003
const MIN_BPM = 40
const MAX_BPM = 180
/** Auto-hide the introductory canvas hint after this many milliseconds. */
const HINT_AUTO_DISMISS_MS = 4500

const el = (id) => document.getElementById(id)
const stage = el('stage')

/** `h('p', { class: 'dim' }, 'text')`; null and false children are skipped. */
function h(tag, props, ...children) {
  const node = document.createElement(tag)
  for (const [key, value] of Object.entries(props || {})) {
    if (value == null || value === false) continue
    if (key.startsWith('on')) node.addEventListener(key.slice(2), value)
    else if (key === 'class') node.className = value
    else node.setAttribute(key, value === true ? '' : value)
  }
  node.append(...children.flat(3).filter((c) => c != null && c !== false))
  return node
}

/** Set text only when it differs, so a node that is read aloud or clicked is left alone. */
const write = (node, text) => {
  if (node.textContent !== text) node.textContent = text
}

let locale = 'en'
let customTitle = null
/** `{ name, midi, beat, duration, end, node, label, fill, result }`, in playing order. */
let notes = []
/** One per note: `{ status: 'pending' | 'ok' | 'bad', held, cents, played }`. */
let marks = []
let bpm = 60
let tolerance = 45
/** idle | listening | countin | playing | paused | finished */
let phase = 'idle'
let startedAt = 0
let elapsedBefore = 0
let lastBeats = 0
let cursor = 0
let streak = 0
let bestStreak = 0
let best = null
let micBlocked = false
let idleHintDismissed = false
let idleHintTimer = null
let lastScore = null
/** Beats the learner has dragged the timeline ahead (positive) or back (negative)
 * to look at notes off the stage. Display only: judging always uses the real
 * play head, so peeking is locked while the tune moves. */
let peek = 0
/** The pitch being judged, and the detector's best guess when it is unsure. */
let pitch = null
let guess = null

const displayNote = (name) => localizeNoteName(name, locale)
const displayMidi = (midi) => localizeMidi(midi, locale)

function updateTempoUi() {
  const still = phase === 'idle' || phase === 'finished'
  el('bpm').textContent = t('bpm', locale, { bpm })
  el('slower').setAttribute('aria-label', t('slower', locale))
  el('faster').setAttribute('aria-label', t('faster', locale))
  el('slower').disabled = !still || bpm <= MIN_BPM
  el('faster').disabled = !still || bpm >= MAX_BPM
}

function applyLocale(next) {
  locale = normalizeLocale(next)
  document.documentElement.lang = locale
  document.documentElement.dir = isRtlLocale(locale) ? 'rtl' : 'ltr'
  el('title').textContent = customTitle || t('warm_up_scale', locale)
  for (let i = 0; i < notes.length; i++) {
    const note = notes[i]
    note.label.textContent = displayNote(note.name)
    const mark = marks[i]
    if (mark && mark.status === 'bad') {
      note.result.textContent =
        mark.played && mark.played !== note.name ? displayNote(mark.played) : '✗'
    }
  }
  updateTempoUi()
  layout()
  renderControls()
  renderHint()
  renderStats()
  if (phase === 'finished' && !el('results').hidden && lastScore != null) {
    showResults(lastScore)
  }
}

// ---------- layout: time runs across, pitch runs up ----------
let geometry = { hit: 0, perBeat: 200, y: () => 0, bar: 30, low: 58, high: 72 }
function layout() {
  const width = stage.clientWidth
  const height = stage.clientHeight
  const midis = notes.map((n) => n.midi).filter((m) => m != null)
  let low = Math.min(...midis, 60) - 1.5
  let high = Math.max(...midis, 60) + 1.5
  const spare = Math.max(0, 8 - (high - low)) / 2
  low -= spare
  high += spare
  const top = 14
  const usable = Math.max(60, height - top - 30)
  const step = usable / (high - low)
  geometry = {
    hit: (width * parseFloat(getComputedStyle(stage).getPropertyValue('--hit'))) / 100,
    perBeat: Math.min(220, Math.max(90, width / 4.5)),
    y: (midi) => top + (high - midi) * step,
    bar: Math.min(44, Math.max(24, step * 1.6)),
    low,
    high,
  }
  const named = [...new Set(midis)]
  el('lanes').replaceChildren(
    ...named.map((midi) =>
      h(
        'div',
        { class: 'lane', style: `top:${geometry.y(midi)}px` },
        h('span', null, displayMidi(midi)),
      ),
    ),
  )
  for (const note of notes) {
    const middle = geometry.y(note.midi ?? (low + high) / 2)
    note.top = middle - geometry.bar / 2
    note.node.style.width = note.duration * geometry.perBeat + 'px'
    note.node.style.height = geometry.bar + 'px'
  }
  const beats = (notes.at(-1)?.end ?? 0) + 2
  el('ticks').replaceChildren(
    ...Array.from({ length: beats + 1 }, (_, beat) =>
      h('div', { class: beat % 4 === 0 ? 'tick bar' : 'tick' }),
    ),
  )
}
new ResizeObserver(layout).observe(stage)

function build(list) {
  let beat = 1 // the first note starts one beat in, so it can be seen coming
  notes = []
  for (const raw of list) {
    const name = String((typeof raw === 'string' ? raw : raw?.name ?? raw?.note) || '').trim()
    if (!name) continue
    const duration = Number(raw?.duration) > 0 ? Number(raw.duration) : 1
    const fill = h('i')
    const label = h('span', null, displayNote(name))
    const result = h('small')
    notes.push({
      name,
      midi: noteToMidi(name),
      beat,
      duration,
      end: beat + duration,
      fill,
      label,
      result,
      node: h('div', { class: 'note' }, fill, label, result),
    })
    beat += duration
  }
  el('notes').replaceChildren(...notes.map((n) => n.node))
  reset()
  layout()
}

function reset() {
  marks = notes.map(() => ({ status: 'pending', held: 0, cents: null, played: null }))
  cursor = streak = bestStreak = 0
  elapsedBefore = lastBeats = 0
  peek = 0
  for (const note of notes) {
    note.node.className = 'note'
    note.fill.style.width = '0'
    note.result.textContent = ''
  }
}

// ---------- clock ----------
const elapsed = () => {
  if (phase === 'listening') {
    if (playerCtx) {
      if (tuneOrigin == null) return 0
      if (playerCtx.state === 'running') {
        return Math.max(0, playerCtx.currentTime - tuneOrigin)
      }
    }
    return Math.max(0, (performance.now() - startedAt) / 1000)
  }
  if (phase === 'playing') {
    return elapsedBefore + (performance.now() - startedAt) / 1000
  }
  return elapsedBefore
}
const beatsNow = () => (elapsed() * bpm) / 60

// ---------- microphone ----------
let audio = null
let analyser = null
let stream = null
let samples = null

async function openMic() {
  if (stream) return
  stream = await navigator.mediaDevices.getUserMedia({
    // The browser's voice processing bends sustained notes.
    audio: { echoCancellation: false, noiseSuppression: false, autoGainControl: false },
  })
  audio = new (window.AudioContext || window.webkitAudioContext)()
  // Created after the permission prompt, so it may start out suspended.
  audio.resume().catch(() => {})
  analyser = audio.createAnalyser()
  analyser.fftSize = 4096
  analyser.smoothingTimeConstant = 0
  samples = new Float32Array(analyser.fftSize)
  audio.createMediaStreamSource(stream).connect(analyser)
}
function closeMic() {
  analyser?.disconnect()
  audio?.close().catch(() => {})
  stream?.getTracks().forEach((track) => track.stop())
  analyser = audio = stream = null
  pitch = guess = null
}

/** Read the microphone; returns what to tell the learner about it. */
function listen() {
  pitch = guess = null
  if (!analyser) return micBlocked ? t('mic_is_off', locale) : t('mic_off_until_start', locale)
  analyser.getFloatTimeDomainData(samples)
  let power = 0
  for (const s of samples) power += s * s
  if (Math.sqrt(power / samples.length) < SILENCE) return t('listening', locale)
  const found = detectPitch(samples, audio.sampleRate, { minClarity: CLARITY })
  if (!found) return t('hold_steady', locale)
  const midi = freqToMidiFloat(found.freq)
  guess = { midi, name: midiToName(midi), label: displayMidi(midi) }
  if (found.belowThreshold) return t('hold_steady', locale)
  pitch = guess
  return t('hearing', locale, { note: guess.label })
}

// ---------- the tune, played back so it can be heard first ----------
// Reuse a single AudioContext across Listen-first runs so iOS WKWebView never
// strands a recreated context in 'suspended' after BPM edits or repeated plays.
let playerCtx = null
let playerMaster = null
let playerVoices = []
let tuneOrigin = null
let listenRunId = 0

function ensurePlayerContext() {
  const AC = window.AudioContext || window.webkitAudioContext
  if (!AC) return null
  if (!playerCtx || playerCtx.state === 'closed') {
    playerCtx = new AC()
  }
  return playerCtx
}

function clearTuneVoices() {
  const ctx = playerCtx
  const master = playerMaster
  const voices = playerVoices
  playerMaster = null
  playerVoices = []
  tuneOrigin = null
  if (master) {
    try {
      if (ctx && ctx.state === 'running') {
        master.gain.cancelScheduledValues(ctx.currentTime)
        master.gain.setValueAtTime(0, ctx.currentTime)
      }
      master.disconnect()
    } catch {}
  }
  for (const voice of voices) {
    try {
      voice.stop()
    } catch {}
    try {
      voice.disconnect()
    } catch {}
  }
}

function stopTune() {
  listenRunId++
  clearTuneVoices()
}

function closePlayer() {
  stopTune()
  const ctx = playerCtx
  playerCtx = null
  ctx?.close().catch(() => {})
}

async function scheduleTunePlayback(ctx, resumed, runId, runBpm) {
  try {
    await resumed
  } catch {
    // Fall back to visual scroll if the platform refused audio resume.
  }
  if (runId !== listenRunId || phase !== 'listening') return
  if (!ctx || ctx.state === 'closed') {
    startedAt = performance.now()
    return
  }
  const lead = 0.04
  const origin = ctx.currentTime + lead
  tuneOrigin = origin
  startedAt = performance.now() + lead * 1000
  const master = ctx.createGain()
  master.gain.setValueAtTime(0.25, origin)
  master.connect(ctx.destination)
  const voices = []
  for (const item of scheduleNotes(notes, runBpm, origin)) {
    const voice = ctx.createOscillator()
    const envelope = ctx.createGain()
    voice.type = 'triangle'
    voice.frequency.setValueAtTime(item.freq, item.from)
    envelope.gain.setValueAtTime(0, origin)
    envelope.gain.setValueAtTime(0, item.from)
    envelope.gain.linearRampToValueAtTime(1, item.attackEnd)
    if (item.sustainEnd > item.attackEnd + 0.0005) {
      envelope.gain.setValueAtTime(1, item.sustainEnd)
    }
    envelope.gain.linearRampToValueAtTime(0, item.to)
    voice.connect(envelope).connect(master)
    voice.start(item.from)
    voice.stop(item.to)
    voices.push(voice)
  }
  playerMaster = master
  playerVoices = voices
}

// ---------- judging ----------
function judge(beats, step) {
  while (cursor < notes.length) {
    const note = notes[cursor]
    const mark = marks[cursor]
    if (note.beat - beats > LEAD_IN) break
    const over = beats > note.end + 0.05
    if (beats >= note.beat && !over && pitch && note.midi != null) {
      const cents = (pitch.midi - note.midi) * 100
      if (Math.abs(cents) <= tolerance) {
        mark.held += step
        mark.cents = cents
        mark.played ??= pitch.name
      }
    }
    if (mark.held >= Math.max(0.05, note.duration * HOLD)) settle(cursor, 'ok')
    else if (over) settle(cursor, 'bad')
    else break
    cursor++
  }
  if (cursor >= notes.length) finish()
}

function settle(i, status) {
  const note = notes[i]
  const mark = marks[i]
  mark.status = status
  if (status === 'bad' && pitch && note.midi != null) {
    mark.cents ??= (pitch.midi - note.midi) * 100
    mark.played ??= pitch.name
  }
  streak = status === 'ok' ? streak + 1 : 0
  bestStreak = Math.max(bestStreak, streak)
  note.result.textContent =
    status === 'ok'
      ? '✓'
      : mark.played && mark.played !== note.name
        ? displayNote(mark.played)
        : '✗'
  void alex.emitEvent(status === 'ok' ? 'note_correct' : 'note_wrong', {
    target: note.name,
    played: mark.played,
    centsOff: mark.cents,
  })
  renderStats()
}

const hits = () => marks.filter((m) => m.status === 'ok').length
const done = () => marks.filter((m) => m.status !== 'pending').length

// ---------- frame ----------
function frame() {
  requestAnimationFrame(frame)
  const beats = beatsNow()
  const step = Math.max(0, beats - lastBeats)
  lastBeats = beats
  const heard = listen()

  const width = stage.clientWidth
  notes.forEach((note, i) => {
    const x = geometry.hit + (note.beat - beats - peek) * geometry.perBeat
    const length = note.duration * geometry.perBeat
    if (x + length < -20 || x > width + 20) {
      note.node.style.visibility = 'hidden'
      return
    }
    note.node.style.visibility = ''
    note.node.style.transform = `translate(${x}px, ${note.top}px)`
    const mark = marks[i]
    const moving = phase === 'playing' || phase === 'listening'
    const now =
      moving && mark.status === 'pending' && note.beat - beats <= LEAD_IN && beats <= note.end
    note.node.className = 'note ' + (now ? 'now' : mark.status === 'pending' ? '' : mark.status)
    const share =
      mark.status !== 'pending'
        ? mark.held / note.duration
        : now
          ? (beats - note.beat) / note.duration
          : 0
    note.fill.style.width = Math.min(1, Math.max(0, share)) * 100 + '%'
  })
  const ticks = el('ticks').children
  for (let beat = 0; beat < ticks.length; beat++)
    ticks[beat].style.transform = `translateX(${geometry.hit + (beat - beats - peek) * geometry.perBeat}px)`

  showEar(heard, beats)
  if (phase === 'playing') judge(beats, step)
  else if (phase === 'listening' && beats > (notes.at(-1)?.end ?? 0) + 0.5) stopListening()
}

/** The tuner: the note heard, how far it is from the target, and a dot on the line. */
function showEar(heard, beats) {
  const shown = pitch || guess
  // Judge against the note on the line; between notes, against the next one.
  const target =
    notes.find((n) => beats >= n.beat && beats <= n.end) ??
    notes[Math.min(cursor, notes.length - 1)]
  write(el('mic'), heard)
  write(el('heard'), shown ? shown.label : '–')
  el('heard').classList.toggle('dim', !pitch)
  el('you').hidden = !shown
  if (!shown) {
    el('needle').style.left = '50%'
    el('needle').style.background = ''
    return
  }
  const cents = (shown.midi - (target?.midi ?? Math.round(shown.midi))) * 100
  const off = Math.abs(cents)
  const tone = off <= tolerance ? 'ok' : off <= tolerance * 2 ? 'near' : 'bad'
  el('needle').style.left = 50 + Math.max(-50, Math.min(50, cents)) + '%'
  el('needle').style.background = `var(--${tone})`
  const clamped = Math.max(geometry.low + 0.3, Math.min(geometry.high - 0.3, shown.midi))
  el('you').className = 'you ' + (pitch ? tone : '')
  el('you').style.transform = `translateY(${geometry.y(clamped)}px)`
}

// ---------- flow ----------
async function start() {
  clearIdleHintTimer()
  idleHintDismissed = true
  stopListening()
  micBlocked = false
  try {
    const answer = await alex.requestCapability('microphone', t('mic_reason', locale))
    if (!answer?.granted) throw Error('denied')
    await openMic()
  } catch {
    closeMic()
    micBlocked = true
    return go('idle')
  }
  reset()
  go('countin')
  for (let n = COUNT_IN; n > 0; n--) {
    el('count').replaceChildren(h('b', null, String(n)))
    await new Promise((resolve) => setTimeout(resolve, 60000 / bpm))
    if (phase !== 'countin') return
  }
  startedAt = performance.now()
  go('playing')
}

function pause() {
  elapsedBefore = elapsed()
  go('paused')
}
function resume() {
  startedAt = performance.now()
  go('playing')
}

function finish() {
  // Whatever was not reached counts as missed.
  marks.forEach((mark, i) => {
    if (mark.status === 'pending') settle(i, 'bad')
  })
  cursor = notes.length
  elapsedBefore = elapsed()
  closeMic()
  const score = notes.length ? hits() / notes.length : 0
  lastScore = score
  if (best == null || score > best) {
    best = score
    alex.persistState({ best }).catch(() => {})
  }
  void alex.complete(1, score)
  go('finished')
  showResults(score)
}

function startListening() {
  clearIdleHintTimer()
  idleHintDismissed = true
  stopTune()
  reset()
  const runId = ++listenRunId
  const ctx = ensurePlayerContext()
  // Call resume() synchronously inside the user-gesture handler so iOS WKWebView
  // unlocks playback regardless of BPM changes or prior Listen-first runs.
  const resumed = ctx ? ctx.resume().catch(() => {}) : Promise.resolve()
  startedAt = performance.now()
  go('listening')
  void scheduleTunePlayback(ctx, resumed, runId, bpm)
}
function stopListening() {
  if (phase !== 'listening') return
  stopTune()
  reset()
  go('idle')
}

function leave() {
  closePlayer()
  closeMic()
  if (phase === 'finished') return
  reset()
  go('idle')
}

function go(next) {
  phase = next
  if (!canPeek()) peek = 0
  stage.classList.toggle('locked', !canPeek())
  el('count').hidden = phase !== 'countin'
  if (phase !== 'finished') el('results').hidden = true
  updateTempoUi()
  renderControls()
  renderHint()
  renderStats()
}

// ---------- panels ----------
const button = (label, onclick, cls = '') =>
  h('button', { type: 'button', class: 'btn ' + cls, onclick }, label)

function renderControls() {
  const again = done() > 0
  el('controls').replaceChildren(
    ...{
      idle: [
        button(t('listen_first', locale), startListening),
        button(t(again ? 'start_again' : 'start', locale), start, 'primary'),
      ],
      listening: [button(t('stop', locale), stopListening)],
      countin: [button(t('cancel', locale), leave)],
      playing: [button(t('pause', locale), pause), button(t('finish_now', locale), finish)],
      paused: [
        button(t('resume', locale), resume, 'primary'),
        button(t('start_again', locale), start),
      ],
      finished: [
        button(t('listen_first', locale), startListening),
        button(t('start_again', locale), start, 'primary'),
      ],
    }[phase],
  )
}

function clearIdleHintTimer() {
  if (idleHintTimer != null) {
    clearTimeout(idleHintTimer)
    idleHintTimer = null
  }
}

function dismissIdleHint() {
  clearIdleHintTimer()
  if (idleHintDismissed) return
  idleHintDismissed = true
  renderHint()
}

function renderHint() {
  const hint = el('hint')
  hint.className = 'hint'
  if (micBlocked && phase === 'idle') {
    clearIdleHintTimer()
    hint.className = 'hint warn'
    hint.replaceChildren(
      t('mic_needed', locale),
      button(t('allow_microphone', locale), start, 'sm'),
    )
    hint.hidden = false
    return
  }
  if (phase === 'idle') {
    if (idleHintDismissed) {
      clearIdleHintTimer()
      hint.hidden = true
      return
    }
    hint.className = 'hint dismissible'
    hint.replaceChildren(t('idle_hint', locale))
    hint.hidden = false
    if (idleHintTimer == null) {
      idleHintTimer = setTimeout(dismissIdleHint, HINT_AUTO_DISMISS_MS)
    }
    return
  }
  clearIdleHintTimer()
  if (phase === 'listening') {
    hint.replaceChildren(t('listening_hint', locale))
    hint.hidden = false
  } else if (phase === 'paused') {
    hint.replaceChildren(t('paused', locale))
    hint.hidden = false
  } else {
    hint.hidden = true
  }
}

el('hint').addEventListener('click', () => {
  if (phase === 'idle' && !micBlocked) dismissIdleHint()
})

function renderStats() {
  const stat = (value, label) =>
    h('div', { class: 'stat' }, h('b', null, value), h('span', { class: 'label' }, label))
  const judged = done()
  el('stats').replaceChildren(
    stat(judged ? Math.round((hits() / judged) * 100) + '%' : '–', t('in_tune', locale)),
    stat(judged + '/' + notes.length, t('notes', locale)),
    stat(String(streak), t('streak', locale)),
    ...(best == null ? [] : [stat(Math.round(best * 100) + '%', t('best', locale))]),
  )
}

function showResults(score) {
  const percent = Math.round(score * 100)
  el('results').replaceChildren(
    h(
      'div',
      { class: 'card', role: 'dialog', 'aria-label': t('your_result', locale) },
      h(
        'h2',
        null,
        t(score >= 0.9 ? 'result_great' : score >= 0.6 ? 'result_near' : 'result_keep', locale),
      ),
      h('div', { class: 'big' }, percent + '%'),
      h(
        'p',
        { class: 'dim' },
        t('result_summary', locale, { hits: hits(), total: notes.length, streak: bestStreak }),
      ),
      h(
        'div',
        { class: 'cells' },
        notes.map((note, i) => {
          const mark = marks[i]
          const off = Math.round(mark.cents)
          const cents =
            mark.cents == null ? t('missed', locale) : (off > 0 ? '+' : '') + off + '¢'
          return h(
            'div',
            { class: 'cell ' + mark.status },
            displayNote(note.name),
            h('small', null, cents),
          )
        }),
      ),
      h(
        'div',
        { class: 'row' },
        button(t('close', locale), () => (el('results').hidden = true)),
        button(t('try_again', locale), start, 'primary'),
      ),
    ),
  )
  el('results').hidden = false
  el('results').querySelector('.primary').focus()
}

function setBpm(value) {
  bpm = Math.max(MIN_BPM, Math.min(MAX_BPM, Math.round(value)))
  updateTempoUi()
}
el('slower').onclick = () => setBpm(bpm - 5)
el('faster').onclick = () => setBpm(bpm + 5)

// ---------- peeking ----------
// Drag the stage sideways (or scroll horizontally) to look along the timeline
// while the tune is still. Only horizontal movement is used; the page itself
// never scrolls.
function canPeek() {
  return phase === 'idle' || phase === 'paused' || phase === 'finished'
}

function setPeek(value) {
  const beats = beatsNow()
  const max = Math.max(0, (notes.at(-1)?.end ?? 0) - beats)
  peek = Math.max(-beats, Math.min(max, value))
}

let drag = null
stage.addEventListener('pointerdown', (e) => {
  if (phase === 'idle' && !micBlocked && !idleHintDismissed) dismissIdleHint()
  if (!canPeek() || e.button !== 0) return
  if (e.target.closest('button, .over, .count')) return
  drag = { id: e.pointerId, x: e.clientX, peek }
  stage.setPointerCapture(e.pointerId)
  stage.classList.add('dragging')
})
stage.addEventListener('pointermove', (e) => {
  if (!drag || e.pointerId !== drag.id) return
  if (!canPeek()) return endDrag(e)
  setPeek(drag.peek - (e.clientX - drag.x) / geometry.perBeat)
})
function endDrag(e) {
  if (!drag || e.pointerId !== drag.id) return
  drag = null
  stage.classList.remove('dragging')
  if (stage.hasPointerCapture(e.pointerId)) stage.releasePointerCapture(e.pointerId)
}
stage.addEventListener('pointerup', endDrag)
stage.addEventListener('pointercancel', endDrag)
stage.addEventListener(
  'wheel',
  (e) => {
    if (!canPeek()) return
    const dx = e.deltaX !== 0 ? e.deltaX : e.shiftKey ? e.deltaY : 0
    if (dx === 0) return
    e.preventDefault()
    setPeek(peek + dx / geometry.perBeat)
  },
  { passive: false },
)

// ---------- host ----------
window.addEventListener('pagehide', leave)
document.addEventListener('visibilitychange', () => {
  if (document.hidden && phase === 'playing') pause()
})

alex.onHost(({ type, payload }) => {
  if (type === 'capability_revoked' && payload?.name === 'microphone') {
    leave()
    micBlocked = true
    return go('idle')
  }
  if (type === 'locale_changed') {
    applyLocale(payload?.locale)
    return
  }
  if (type !== 'init') return
  const content = payload?.content || {}
  customTitle = typeof content.title === 'string' && content.title.trim() ? content.title : null
  if (typeof content.tolerance_cents === 'number') tolerance = content.tolerance_cents
  if (typeof payload?.state?.best === 'number') best = payload.state.best
  locale = normalizeLocale(payload?.locale)
  build(Array.isArray(content.notes) && content.notes.length ? content.notes : SCALE)
  setBpm(typeof content.bpm === 'number' ? content.bpm : bpm)
  applyLocale(locale)
})

build(SCALE)
setBpm(bpm)
applyLocale(locale)
go('idle')
requestAnimationFrame(frame)
void alex.ready(['microphone'])

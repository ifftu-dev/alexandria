import {
  MAX_MS,
  SAMPLE_MS,
  LIVE_MS,
  EDGES,
  visible,
  trackable,
  follow,
  goal,
  cue,
  createAdviser,
  createSmoother,
  validFrames,
  poseAt,
  armRaise,
} from './motion.js'

const el = (id) => document.getElementById(id)
const camera = el('camera'),
  clip = el('clip')
const start = el('start'),
  record = el('record'),
  stop = el('stop'),
  finish = el('finish')
/** The line under the screens; `tone` 'error' makes a failure stand out. */
const status = (message, tone = '') => {
  el('status').textContent = message
  el('status').dataset.tone = tone
}
/** What the picture waits on, in order. The pose model takes far longer to
 *  get ready than the camera, so it does that behind the live picture. */
const PREP_STEPS = ['Checking permissions', 'Starting your camera']
/** Show start-up progress at `step` (an index into PREP_STEPS) on the
 *  host's progress card, or hide it. */
function preparing(step = -1) {
  if (step < 0) return void window.alex.progress(null)
  // The disabled start button would only repeat what the card says.
  start.hidden = true
  void window.alex.progress({
    title: 'Starting your camera',
    detail: `Step ${step + 1} of ${PREP_STEPS.length}: ${PREP_STEPS[step]}…`,
    step,
    steps: PREP_STEPS.length,
  })
}
const views = el('views')
/** The cue over the learner's picture; `tone` is 'good', 'quiet' or none. */
function say(text, tone = '') {
  const cue = el('feedback')
  if (cue.textContent !== text) cue.textContent = text
  cue.dataset.tone = tone
  cue.hidden = !text
}
/** On a phone the learner's picture takes the stage once the camera is on. */
function setLive(on) {
  views.toggleAttribute('data-live', on)
  el('idle').hidden = start.hidden = on
  el('coach').classList.toggle('small', on)
  el('you').classList.remove('small')
}
for (const id of ['coach', 'you'])
  el(id).onclick = () => {
    if (!el(id).classList.contains('small')) return
    el('coach').classList.toggle('small')
    el('you').classList.toggle('small')
  }
// Poses are drawn in 400 units on canvases twice that size, so lines stay crisp.
for (const id of ['target', 'live']) el(id).getContext('2d').scale(2, 2)
const MAX_CLIP_BYTES = 1200000
const COUNT_IN = 3
let author = false,
  frames = [],
  duration = 0,
  clipUrl = null
let stream = null,
  detector = null,
  session = 0,
  recording = null,
  counting = 0,
  busy = false
let previewStart = null,
  playFrame = 0,
  hadComparison = false,
  aligned = false
let smooth = createSmoother(),
  advise = createAdviser()

function draw(id, pose, color) {
  const canvas = el(id),
    ctx = canvas.getContext('2d')
  ctx.clearRect(0, 0, canvas.width, canvas.height)
  if (!pose) return
  ctx.strokeStyle = ctx.fillStyle = color
  ctx.lineWidth = 4
  ctx.lineCap = 'round'
  for (const [a, b] of EDGES) {
    if (!visible(pose[a]) || !visible(pose[b])) continue
    ctx.beginPath()
    ctx.moveTo(pose[a][0] * 0.4, pose[a][1] * 0.4)
    ctx.lineTo(pose[b][0] * 0.4, pose[b][1] * 0.4)
    ctx.stroke()
  }
  for (const [x, y, score] of pose.slice(5)) {
    if (score < 35) continue
    ctx.beginPath()
    ctx.arc(x * 0.4, y * 0.4, 3.5, 0, Math.PI * 2)
    ctx.fill()
  }
}

function haltPreview() {
  cancelAnimationFrame(playFrame)
  previewStart = null
  clip.pause()
}
function phaseTime() {
  if (!clip.hidden && !clip.paused) return clip.currentTime * 1000
  return (performance.now() - previewStart) % duration
}
function playReference(loop) {
  haltPreview()
  previewStart = performance.now()
  if (!clip.hidden) {
    clip.currentTime = 0
    clip.loop = loop
    clip.play().catch(() => {
      clip.hidden = true
    })
  }
  function paint() {
    if (previewStart === null) return
    if (!loop && performance.now() - previewStart >= duration) {
      haltPreview()
      return
    }
    draw('target', poseAt(frames, phaseTime()), '#fac078')
    playFrame = requestAnimationFrame(paint)
  }
  paint()
}
function loadReference(content) {
  haltPreview()
  clip.removeAttribute('src')
  clip.hidden = true
  if (clipUrl) URL.revokeObjectURL(clipUrl)
  clipUrl = null
  frames =
    content?.preset === 'arm-raise'
      ? armRaise()
      : validFrames(content?.frames)
        ? content.frames
        : []
  const lastTime = frames.at(-1)?.[0] ?? 0
  duration = Math.min(
    MAX_MS,
    Math.max(
      lastTime,
      Number.isFinite(content?.duration) ? content.duration : 0,
    ),
  )
  const video = content?.clip
  if (
    frames.length &&
    ['video/mp4', 'video/webm'].includes(video?.type) &&
    clip.canPlayType(video.type) &&
    typeof video.data === 'string' &&
    video.data.length <= Math.ceil(MAX_CLIP_BYTES / 3) * 4
  ) {
    try {
      const bytes = Uint8Array.from(atob(video.data), (c) => c.charCodeAt(0))
      clipUrl = URL.createObjectURL(new Blob([bytes], { type: video.type }))
      clip.src = clipUrl
      clip.hidden = false
    } catch {
      /* The recorded skeleton still plays when a codec is unavailable. */
    }
  }
  el('target-label').textContent =
    content?.preset === 'arm-raise' ? 'Coach · example' : 'Coach'
  el('preview').hidden = !frames.length
  el('none').hidden = !!frames.length
  draw('target', frames[0]?.[1], '#fac078')
}
clip.onerror = () => {
  clip.hidden = true
}

function resetCamera() {
  session++
  busy = false
  preparing()
  cancelCount()
  setLive(false)
  el('meter').hidden = true
  if (recording) {
    clearTimeout(recording.timer)
    if (recording.recorder?.state === 'recording') recording.recorder.stop()
    recording = null
  }
  stream?.getTracks().forEach((track) => track.stop())
  stream = null
  camera.srcObject = null
  detector?.close()
  detector = null
  aligned = false
  smooth = createSmoother()
  advise = createAdviser()
  start.disabled = !author && !frames.length
  stop.hidden = record.hidden = true
  el('preview').disabled = false
  start.textContent = 'Start camera'
  haltPreview()
  draw('live', null, '')
  say('')
}
function drawGoal(limb) {
  const ctx = el('live').getContext('2d')
  const [x, y] = goal(limb)
  ctx.strokeStyle = '#fac078'
  ctx.setLineDash([6, 8])
  ctx.beginPath()
  ctx.moveTo(limb.from[0] * 0.4, limb.from[1] * 0.4)
  ctx.lineTo(x * 0.4, y * 0.4)
  ctx.stroke()
  ctx.setLineDash([])
  ctx.beginPath()
  ctx.arc(x * 0.4, y * 0.4, 10, 0, 2 * Math.PI)
  ctx.stroke()
}
async function sample(id) {
  if (id !== session) return
  const sampleTime = performance.now()
  try {
    if (camera.readyState >= 2) {
      const time = !author && previewStart !== null ? phaseTime() : null
      const pose = smooth(await detector.detect(camera), sampleTime)
      if (id !== session) return
      aligned = trackable(pose)
      draw('live', pose, '#65ead3')
      if (recording && aligned && sampleTime >= recording.start) {
        const ms = Math.round(sampleTime - recording.start)
        const last = recording.frames.at(-1)?.[0] ?? -SAMPLE_MS
        if (ms <= MAX_MS && ms - last >= SAMPLE_MS)
          recording.frames.push([
            ms,
            pose.map((p) => p.map((value) => Math.round(value * 10) / 10)),
          ])
      }
      if (author) {
        record.disabled = !recording && !counting && !aligned
        if (recording)
          el('meter').firstElementChild.style.width =
            Math.min(100, ((sampleTime - recording.start) / MAX_MS) * 100) + '%'
        if (!aligned) say('Step back until your whole body is in view', 'quiet')
        else if (recording) say('Recording')
        else say('In view, ready to record', 'good')
      } else {
        const match =
          aligned && time !== null ? follow(pose, frames, time, duration) : null
        if (match) {
          const limb = advise(match.limbs, sampleTime)
          if (limb) drawGoal(limb)
          say(limb ? cue(limb) : 'Matching the coach', limb ? '' : 'good')
          hadComparison = true
          finish.hidden = false
        } else {
          say(
            time !== null && poseAt(frames, time)
              ? 'Step back and face the same way as the coach'
              : 'Wait for the coach',
            'quiet',
          )
        }
      }
    }
    const wait = LIVE_MS - (performance.now() - sampleTime)
    setTimeout(() => sample(id), Math.max(0, wait))
  } catch (err) {
    if (id === session) {
      resetCamera()
      status('Tracking stopped. ' + err.message, 'error')
    }
  }
}

/** Resolves once the camera's picture is on screen, so heavy work that follows
 *  cannot hold it back. The timer covers engines that report no frames. */
function pictureShown() {
  return new Promise((resolve) => {
    setTimeout(resolve, 500)
    const painted = () => requestAnimationFrame(() => setTimeout(resolve))
    if (camera.requestVideoFrameCallback)
      camera.requestVideoFrameCallback(painted)
    else requestAnimationFrame(painted)
  })
}

start.onclick = async () => {
  const id = ++session
  start.disabled = true
  stop.hidden = false
  status('')
  preparing(0)
  try {
    const inference = await window.alex.requestCapability(
      'ml_inference',
      'Finds your joints in the camera picture to compare your movement with the coach.',
    )
    if (id !== session) return
    if (!inference.granted)
      throw Error(
        'Pose tracking needs permission to run on this device.',
      )
    const permission = await window.alex.requestCapability(
      'camera',
      'Track your movement on this device.',
    )
    if (id !== session) return
    if (!permission.granted)
      throw Error('Camera permission is required to track movement.')
    preparing(1)
    const media = await navigator.mediaDevices.getUserMedia({
      video: {
        facingMode: 'user',
        width: { ideal: 640 },
        height: { ideal: 480 },
      },
      audio: false,
    })
    if (id !== session) {
      media.getTracks().forEach((t) => t.stop())
      return
    }
    stream = media
    media.getVideoTracks()[0].onended = () => {
      if (id === session) {
        resetCamera()
        status('Camera disconnected.', 'error')
      }
    }
    camera.srcObject = media
    await camera.play()
    if (id !== session) return
    preparing()
    setLive(true)
    record.hidden = !author
    record.disabled = true
    record.textContent = 'Record movement'
    el('preview').disabled = true
    status('')
    say('Getting pose tracking ready…', 'quiet')
    await pictureShown()
    if (id !== session) return
    const { openDetector } = await import('./vendor/movenet.js')
    if (id !== session) return
    const opened = await openDetector()
    if (id !== session) {
      opened.close()
      return
    }
    detector = opened
    status(
      author
        ? 'Frame your movement, then record up to 12 seconds.'
        : 'Follow the coach at the same pace and camera angle.',
    )
    if (!author) playReference(true)
    void sample(id)
  } catch (err) {
    if (id === session) {
      resetCamera()
      status(err.message || 'Camera unavailable.', 'error')
    }
  }
}
function encodeClip(blob) {
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () =>
      resolve({
        type: blob.type.split(';')[0],
        data: reader.result.split(',')[1],
      })
    reader.onerror = () => reject(Error('Could not read the recording.'))
    reader.readAsDataURL(blob)
  })
}
function beginRecording() {
  let recorder = null
  const chunks = []
  if (typeof MediaRecorder !== 'undefined') {
    const mimeType = ['video/webm', 'video/mp4'].find((type) =>
      MediaRecorder.isTypeSupported(type),
    )
    if (mimeType)
      recorder = new MediaRecorder(stream, {
        mimeType,
        videoBitsPerSecond: 400000,
      })
  }
  const video =
    recorder &&
    new Promise((resolve) => {
      recorder.ondataavailable = (e) => {
        if (e.data.size) chunks.push(e.data)
      }
      recorder.onstop = () =>
        resolve(new Blob(chunks, { type: recorder.mimeType }))
      recorder.onerror = () => resolve(null)
    })
  recorder?.start()
  recording = {
    recorder,
    video,
    frames: [],
    start: performance.now(),
    timer: setTimeout(endRecording, MAX_MS),
  }
  record.textContent = 'Use this take'
  el('meter').firstElementChild.style.width = '0'
  el('meter').hidden = false
  status(
    recorder
      ? 'Recording the video and pose reference.'
      : 'Recording a pose reference on this device.',
  )
}
async function endRecording() {
  const take = recording
  if (!take || busy) return
  busy = true
  recording = null
  el('meter').hidden = true
  clearTimeout(take.timer)
  const id = session
  const length = Math.min(MAX_MS, Math.round(performance.now() - take.start))
  try {
    if (take.recorder?.state === 'recording') take.recorder.stop()
    if (!validFrames(take.frames))
      throw Error('Record a longer take with your body in view.')
    const content = { frames: take.frames, duration: length }
    const video = await take.video
    if (video?.size && video.size <= MAX_CLIP_BYTES)
      content.clip = await encodeClip(video)
    if (id !== session) return
    await window.alex.emitEvent('author_config', content)
    if (id !== session) return
    loadReference(content)
    resetCamera()
    status(
      content.clip
        ? 'Take ready. Replay it, then save the lesson.'
        : 'Pose replay ready. Save the lesson to keep this take.',
    )
  } catch (err) {
    if (id === session) {
      resetCamera()
      status(err.message)
    }
  }
}
/** Count down so the coach can step back into the picture before recording. */
function countIn() {
  const id = session
  let left = COUNT_IN
  record.textContent = 'Cancel'
  const step = () => {
    if (id !== session) return
    el('count').hidden = left === 0
    el('count').textContent = left
    if (left-- > 0) {
      counting = setTimeout(step, 1000)
      return
    }
    counting = 0
    try {
      beginRecording()
    } catch (err) {
      resetCamera()
      status(err.message)
    }
  }
  step()
}
function cancelCount() {
  if (!counting) return
  clearTimeout(counting)
  counting = 0
  el('count').hidden = true
  record.textContent = 'Record movement'
}
record.onclick = () => {
  if (busy) return
  if (recording) return void endRecording()
  if (counting) return cancelCount()
  countIn()
}
stop.onclick = () => {
  resetCamera()
  status('Camera stopped.')
}
finish.onclick = async () => {
  if (!hadComparison) return
  resetCamera()
  await window.alex.complete(1)
  finish.hidden = true
  status('Practice complete.')
}
el('preview').onclick = () => playReference(false)
function leave() {
  resetCamera()
  status('Camera stopped.')
}
window.addEventListener('pagehide', leave)
document.addEventListener('visibilitychange', () => {
  if (document.hidden) leave()
})
window.alex.onHost(({ type, payload }) => {
  if (
    type === 'capability_revoked' &&
    ['camera', 'ml_inference'].includes(payload.name)
  )
    leave()
  if (type !== 'init') return
  author = payload.mode === 'author'
  loadReference(payload.content)
  start.disabled = !author && !frames.length
  el('instruction').textContent = author
    ? 'Record one repetition from an angle your learners can reproduce.'
    : 'Watch the coach, then copy the movement in front of your camera.'
  el('none').textContent = author
    ? 'Your recorded movement plays here.'
    : 'The coach has not added a demonstration yet.'
  status(
    author
      ? 'Your video and tracked joints will be included in the lesson.'
      : frames.length
        ? 'Your camera stays on this device.'
        : 'The coach has not added a demonstration yet.',
  )
  if (!payload.granted_capabilities.includes('camera'))
    start.textContent = 'Enable camera'
  else start.textContent = 'Start camera'
})
window.alex.ready(['camera', 'ml_inference'])

import { expect, it, vi } from 'vitest'
import html from './index.html?raw'

it('shows the published terms, accepts the allowed number of files and waits for a released passing grade', async () => {
  document.body.innerHTML = new DOMParser().parseFromString(html, 'text/html').body.innerHTML
  let init
  const file = { name: 'sketch.txt', size: 2, data: new Uint8Array([97, 98]) }
  const host = {
    onHost: handler => { init = handler },
    ready: vi.fn(),
    pickFiles: async () => ({ files: [file, { ...file, name: 'extra.txt' }] }),
    submit: vi.fn(async () => ({ receipt: "saved_local" })),
    complete: vi.fn(),
    emitEvent: vi.fn(async () => ({ submissions: [] })),
  }
  vi.stubGlobal('alex', host)
  vi.useFakeTimers()
  try {
    await import('./app.js')
    init({ type: 'init', payload: { content: {
      prompt: 'Describe your circuit.', accept: '.txt', max_files: 1, max_file_bytes: 1024,
      rubric: [{ title: 'Clarity', description: 'Trace the signal.', weight: 2, levels: [
        { label: 'Clear', description: 'Labels every connection.', score: 1 },
      ] }],
      completion_rule: 'released_passing', pass_score: 0.75,
      due_at: '2026-12-10T12:00:00Z', cutoff_at: '2026-12-11T12:00:00Z', max_attempts: 2,
    } } })
    const form = document.getElementById('form')
    for (const term of ['Describe your circuit.', 'Clarity', 'Trace the signal.', 'Clear', 'Labels every connection.',
      '75%', '2026-12-10T12:00:00Z', '2026-12-11T12:00:00Z', '2 attempts']) {
      expect(form.textContent).toContain(term)
    }
    await document.getElementById('drop').onclick()
    await form.onsubmit(new Event('submit'))
    expect(host.submit).toHaveBeenCalledWith({
      files: [{ name: 'sketch.txt', size: 2, mime: 'text/plain', data_b64: 'YWI=' }], comment: '',
    }, { type: 'irl_review', skills: [] })
    expect(document.getElementById('status').textContent).toContain('Saved on this device')
    expect(host.complete).not.toHaveBeenCalled()
  } finally {
    vi.useRealTimers()
    vi.unstubAllGlobals()
  }
})

it('restores an on-time upload and confirms the timing before replacing its evidence', async () => {
  vi.resetModules()
  vi.useFakeTimers()
  vi.setSystemTime(new Date('2026-12-01T17:05:00Z'))
  document.body.innerHTML = new DOMParser().parseFromString(html, 'text/html').body.innerHTML
  const config = { prompt: 'Original circuit prompt', due_at: '2026-12-01T17:00:00Z', max_attempts: 1,
    accept: '.txt', completion_rule: 'released_passing', pass_score: 0.7, rubric: [
      { title: 'Original rubric', weight: 1, levels: [{ label: 'Ready', score: 1 }] },
    ] }
  const attempt = { id: 'att-1', number: 1, config, submitted_at: '2026-12-01T16:59:00Z', revisions: [
    { number: 1, submitted_at: '2026-12-01T16:59:00Z', received_at: null, late: false, receipt: 'saved_local',
      files: [{ name: 'original.txt', mime: 'text/plain', size: 5 }], skills: [] },
  ] }
  let init
  const host = { onHost: handler => { init = handler }, ready: vi.fn(),
    emitEvent: vi.fn(async () => ({ attempts: [attempt], submissions: [] })),
    pickFiles: vi.fn(async () => ({ files: [{ name: 'corrected.txt', size: 5, data: new TextEncoder().encode('fixed') }] })),
    submit: vi.fn(async () => ({ receipt: 'saved_local' })), complete: vi.fn() }
  vi.stubGlobal('alex', host)
  try {
    await import('./app.js')
    init({ type: 'init', payload: { durable_review: true, content: { ...config, prompt: 'New edition', rubric: [], pass_score: 0.9 } } })
    await vi.advanceTimersByTimeAsync(0)
    const list = document.getElementById('list')
    expect(list.textContent).toContain('original.txt')
    expect(list.textContent).toContain('Original rubric')
    expect(list.textContent).toContain('70%')
    expect(list.textContent).toContain('Saved on this device')
    ;[...list.querySelectorAll('button')].find(b => b.textContent.includes('Replace')).click()
    expect(document.getElementById('prompt').textContent).toBe('Original circuit prompt')
    await document.getElementById('drop').onclick()
    expect(document.getElementById('files').textContent).toContain('fixed')
    await document.getElementById('form').onsubmit(new Event('submit'))
    expect(host.submit).not.toHaveBeenCalled()
    expect(document.getElementById('status').textContent).toContain('original remains on time')
    await document.getElementById('form').onsubmit(new Event('submit'))
    expect(host.submit.mock.calls[0][1]).toMatchObject({ attempt_id: 'att-1', revision: 2, confirm_late: true })
    attempt.revisions.push({ ...attempt.revisions[0], number: 2, receipt: 'replacement_needs_reopen' })
    init({ type: 'init', payload: { durable_review: true, content: config } })
    await vi.advanceTimersByTimeAsync(0)
    expect(list.textContent).toContain('Replacement kept on this device')
    expect(list.textContent).toContain('Request replacement')
    expect(host.complete).not.toHaveBeenCalled()
  } finally {
    vi.useRealTimers()
    vi.unstubAllGlobals()
  }
})

it('shows delivered revision feedback and lets the learner start the granted attempt after cutoff', async () => {
  vi.resetModules()
  vi.useFakeTimers()
  vi.setSystemTime(new Date('2026-12-03T13:00:00Z'))
  document.body.innerHTML = new DOMParser().parseFromString(html, 'text/html').body.innerHTML
  const config = { prompt: 'Trace the circuit', max_attempts: 2, cutoff_at: '2026-12-02T12:00:00Z', rubric: [] }
  const attempt = { id: 'first', number: 1, submitted_at: '2026-12-01T16:00:00Z', config,
    review_state: 'revision_requested', revisions: [], outcomes: [
      { kind: 'revision_requested', revision: 1, feedback: 'Label the return path', new_due_at: '2026-12-05T12:00:00Z' },
    ] }
  let init
  vi.stubGlobal('alex', { onHost: handler => { init = handler }, ready: vi.fn(),
    emitEvent: async () => ({ attempts: [
      { ...attempt, id: 'second', number: 2, review_state: 'claimed', outcomes: [] }, attempt,
    ], submissions: [] }) })
  try {
    await import('./app.js')
    init({ type: 'init', payload: { durable_review: true, content: config } })
    await vi.advanceTimersByTimeAsync(0)
    expect(document.getElementById('list').textContent).toContain('Label the return path')
    expect(document.getElementById('start').hidden).toBe(false)
  } finally {
    vi.useRealTimers()
    vi.unstubAllGlobals()
  }
})

it('shows delivered marks using the frozen rubric, original feedback and the activity completion result', async () => {
  vi.resetModules()
  vi.useFakeTimers()
  document.body.innerHTML = new DOMParser().parseFromString(html, 'text/html').body.innerHTML
  let init
  const config = { prompt: 'Draw the roots.', accept: 'image/*', max_files: 1,
    completion_rule: 'released_passing', rubric: [{ id: 'axis', title: 'Scale', levels: [{ id: 'ok', label: 'Accurate' }] }] }
  const attempts = [
    { id: 'one', number: 1, review_state: 'revision_requested', outcomes: [{ kind: 'revision_requested', marks: {}, feedback: 'Label the scale.', revision: 1 }] },
    { id: 'two', number: 2, review_state: 'released', outcomes: [{ kind: 'released', score: 1, marks: { axis: 'ok' }, feedback: 'Clear labels.', revision: 1 }] },
  ].map(a => ({ ...a, config, submitted_at: '2026-11-01', revisions: [{ number: 1, receipt: 'received_by_staff', files: [], submitted_at: '2026-11-01' }] }))
  vi.stubGlobal('alex', { onHost: cb => { init = cb }, ready: vi.fn(),
    emitEvent: async () => ({ attempts, submissions: [], progress: { status: 'completed' } }) })
  try {
    await import('./app.js')
    init({ type: 'init', payload: { durable_review: true, content: config } })
    await vi.advanceTimersByTimeAsync(0)
    const list = document.getElementById('list')
    expect(list.textContent).toContain('Label the scale.')
    expect(list.textContent).toContain('Scale: Accurate')
    expect(document.body.textContent).toContain('Activity complete')
  } finally { vi.useRealTimers(); vi.unstubAllGlobals() }
})

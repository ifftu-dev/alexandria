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
    submit: vi.fn(async () => ({})),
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
    expect(host.complete).not.toHaveBeenCalled()
  } finally {
    vi.useRealTimers()
    vi.unstubAllGlobals()
  }
})

;(function () {
  'use strict'

  const POLL_MS = 30000
  const THUMB_MAX_BYTES = 4 * 1024 * 1024
  const MIME = {
    png: 'image/png',
    jpg: 'image/jpeg',
    jpeg: 'image/jpeg',
    gif: 'image/gif',
    webp: 'image/webp',
    heic: 'image/heic',
    pdf: 'application/pdf',
    mp4: 'video/mp4',
    mov: 'video/quicktime',
    webm: 'video/webm',
    mp3: 'audio/mpeg',
    m4a: 'audio/mp4',
    wav: 'audio/wav',
    ogg: 'audio/ogg',
    txt: 'text/plain',
  }
  const STATUS = {
    saved_local: 'Saved on this device',
    transferring: 'Transferring to staff',
    replacement_needs_reopen: 'Replacement kept on this device. Staff claimed the original. Request reopening to replace it.',
    received_by_staff: 'Received by staff',
    claimed: 'Claimed by reviewer',
    revision_requested: 'Revision requested',
    recommended: 'Result recommended',
    released: 'Result released',
    pending: 'Waiting for review',
    reviewed: 'Reviewed',
    rejected: 'Sent back',
  }

  const config = {
    default_skills: [],
    prompt: '',
    accept: '*/*',
    max_files: null,
    completion_rule: null,
    max_file_bytes: 20 * 1024 * 1024,
  }
  /** Attached files: `{ name, mime, size, data_b64 }`. */
  let files = []
  let skills = []
  let sending = false
  let durable = false
  let published = {}
  let history = []
  let editing = null
  let nextRevision = 1
  let confirmedLate = false
  let knownHistory = false
  let refreshSequence = 0
  let previewUrls = []

  const el = (id) => document.getElementById(id)

  /** `h('p', { class: 'dim' }, 'text')`; null and false children are skipped. */
  function h(tag, props, ...children) {
    const node = document.createElement(tag)
    for (const [key, value] of Object.entries(props || {})) {
      if (value == null || value === false) continue
      if (key.startsWith('on')) node.addEventListener(key.slice(2), value)
      else if (key === 'class') node.className = value
      else if (key === 'style') node.style.cssText = value
      else node.setAttribute(key, value === true ? '' : value)
    }
    node.append(...children.flat(3).filter((c) => c != null && c !== false))
    return node
  }

  const bytes = (n) =>
    n < 1024
      ? n + ' B'
      : n < 1024 * 1024
        ? Math.round(n / 1024) + ' KB'
        : +(n / 1024 / 1024).toFixed(1) + ' MB'
  const percent = (value) => Math.round((Number(value) || 0) * 100) + '%'
  const parse = (json, fallback) => {
    try {
      return JSON.parse(json) ?? fallback
    } catch {
      return fallback
    }
  }

  function say(message, tone) {
    el('status').textContent = message || ''
    el('status').className = 'say ' + (tone || '')
  }

  // ---------- what the lesson accepts ----------
  const accepted = () =>
    config.accept
      .split(',')
      .map((part) => part.trim().toLowerCase())
      .filter((part) => part && part !== '*/*')
  /** "audio/*,application/pdf" → "audio or PDF". */
  function acceptedWords() {
    const words = accepted().map((part) => {
      if (part.endsWith('/*'))
        return part === 'image/*' ? 'images' : part.slice(0, -2)
      return (part.split(/[/.]/).pop() || part).toUpperCase()
    })
    if (!words.length) return 'any kind of file'
    const last = words.pop()
    const list = words.length ? words.join(', ') + ' or ' + last : last
    return list[0].toUpperCase() + list.slice(1)
  }
  function allowed(name, mime) {
    const rules = accepted()
    if (!rules.length) return true
    const ext = '.' + (name.split('.').pop() || '').toLowerCase()
    return rules.some((rule) =>
      rule.endsWith('/*')
        ? mime.startsWith(rule.slice(0, -1))
        : rule === mime || rule === ext,
    )
  }

  // ---------- files ----------
  const base64 = (data) => {
    let binary = ''
    for (let i = 0; i < data.length; i += 0x8000)
      binary += String.fromCharCode.apply(null, data.subarray(i, i + 0x8000))
    return btoa(binary)
  }
  const mimeOf = (name, type) =>
    type || MIME[(name.split('.').pop() || '').toLowerCase()] || 'application/octet-stream'

  /** Attach one file given its name, size and a way to read its bytes. */
  async function attach(name, size, type, read) {
    if (durable && !editing) return
    confirmedLate = false
    const mime = mimeOf(name, type)
    if (!allowed(name, mime))
      return say(name + ' is not a kind of file this lesson accepts.', 'bad')
    if (size > config.max_file_bytes)
      return say(
        name + ' is larger than ' + bytes(config.max_file_bytes) + '.',
        'bad',
      )
    const data = await read()
    if (config.max_files && files.length >= config.max_files)
      return say('Maximum number of files reached.', 'bad')
    files.push({ name, mime, size, data_b64: base64(data) })
    say('')
    renderFiles()
  }

  function thumb(file) {
    if (file.mime.startsWith('image/') && file.size <= THUMB_MAX_BYTES)
      return h('img', {
        class: 'thumb',
        alt: '',
        src: 'data:' + file.mime + ';base64,' + file.data_b64,
      })
    const kind = file.mime.startsWith('audio/')
      ? 'AUDIO'
      : file.mime.startsWith('video/')
        ? 'VIDEO'
        : file.mime.startsWith('image/')
          ? 'IMG'
          : (file.name.split('.').pop() || 'FILE').slice(0, 4).toUpperCase()
    return h('span', { class: 'thumb' }, kind)
  }
  const fileRow = (file, action) =>
    h(
      'li',
      { class: 'file' },
      thumb(file),
      h(
        'span',
        { class: 'name' },
        h('b', null, file.name),
        h('span', { class: 'dim small' }, bytes(file.size || 0)),
      ),
      action,
    )

  function renderFiles() {
    for (const url of previewUrls) URL.revokeObjectURL(url)
    previewUrls = []
    el('files').replaceChildren(
      ...files.map((file, i) =>
        h('li', null, h('ul', { class: 'files' }, fileRow(
          file,
          h(
            'button',
            {
              type: 'button',
              class: 'btn icon',
              'aria-label': 'Remove ' + file.name,
              onclick() {
                confirmedLate = false
                files.splice(i, 1)
                renderFiles()
              },
            },
            '×',
          ),
        )), preview(file)),
      ),
    )
    el('drop').firstElementChild.textContent = files.length
      ? 'Add another file'
      : 'Add files'
    el('send').disabled = sending || !files.length
    if (!files.length && !el('status').textContent)
      say('Add at least one file to send.')
  }

  function preview(file) {
    let viewer
    if (file.mime.startsWith('image/')) {
      viewer = h('img', { class: 'preview', alt: file.name, src: 'data:' + file.mime + ';base64,' + file.data_b64 })
    } else if (file.mime.startsWith('text/')) {
      const prefix = Uint8Array.from(atob(file.data_b64.slice(0, 43692)), ch => ch.charCodeAt(0))
      viewer = h('pre', { class: 'preview' }, new TextDecoder().decode(prefix.slice(0, 32768)))
    } else if (/^(audio|video)\//.test(file.mime)) {
      const content = Uint8Array.from(atob(file.data_b64), ch => ch.charCodeAt(0))
      const url = URL.createObjectURL(new Blob([content], { type: file.mime }))
      previewUrls.push(url)
      viewer = h(file.mime.split('/')[0], { class: 'preview', controls: true, preload: 'metadata', src: url })
    } else {
      viewer = h('button', { type: 'button', class: 'btn sm', onclick: () => download(file) }, 'Save a copy to inspect')
    }
    return h('details', null, h('summary', null, 'Preview ' + file.name), viewer)
  }

  function download(file) {
    try {
      const data = Uint8Array.from(atob(file.data_b64 || ''), (c) =>
        c.charCodeAt(0),
      )
      const url = URL.createObjectURL(
        new Blob([data], { type: file.mime || 'application/octet-stream' }),
      )
      const link = h('a', { href: url, download: file.name || 'download' })
      document.body.append(link)
      link.click()
      link.remove()
      setTimeout(() => URL.revokeObjectURL(url), 1500)
    } catch {
      say(file.name + ' could not be saved.', 'bad')
    }
  }

  // The sandboxed iframe cannot open a file dialog itself, so the host does.
  el('drop').onclick = async () => {
    try {
      const picked = await alex.pickFiles({ multiple: true })
      for (const file of picked?.files ?? [])
        await attach(file.name, file.size, '', async () =>
          file.data instanceof Uint8Array ? file.data : new Uint8Array(file.data),
        )
    } catch {
      say('The file picker could not be opened.', 'bad')
    }
  }
  el('drop').ondragover = (e) => {
    e.preventDefault()
    el('drop').classList.add('over')
  }
  el('drop').ondragleave = () => el('drop').classList.remove('over')
  el('drop').ondrop = async (e) => {
    e.preventDefault()
    el('drop').classList.remove('over')
    for (const file of e.dataTransfer?.files ?? [])
      await attach(
        file.name,
        file.size,
        file.type,
        async () => new Uint8Array(await file.arrayBuffer()),
      )
  }

  // ---------- skills ----------
  function renderSkills() {
    const input = el('skill')
    el('skills').replaceChildren(
      ...skills.map((skill, i) =>
        h(
          'span',
          { class: 'chip' },
          skill,
          h(
            'button',
            {
              type: 'button',
              'aria-label': 'Remove ' + skill,
              onclick() {
                skills.splice(i, 1)
                renderSkills()
              },
            },
            '×',
          ),
        ),
      ),
      input,
    )
  }
  function addSkill(refocus) {
    const input = el('skill')
    const name = input.value.replace(/,/g, ' ').trim()
    input.value = ''
    if (!name || skills.some((s) => s.toLowerCase() === name.toLowerCase()))
      return
    skills.push(name)
    renderSkills()
    if (refocus) input.focus()
  }
  el('skill').onkeydown = (e) => {
    if (e.key === 'Enter' || e.key === ',') {
      e.preventDefault()
      addSkill(true)
    } else if (e.key === 'Backspace' && !e.target.value && skills.length) {
      skills.pop()
      renderSkills()
      el('skill').focus()
    }
  }
  el('skill').onblur = () => addSkill(false)

  // ---------- sending ----------
  el('form').onsubmit = async (e) => {
    e.preventDefault()
    if (sending || !files.length || (durable && !editing)) return
    const lateReplacement = editing && nextRevision > 1 && Date.now() > Date.parse(editing.config.due_at)
    if (lateReplacement && !confirmedLate) {
      confirmedLate = true
      say(editing.revisions[0].late
        ? 'This replacement is late. Both revisions keep their submission times. Confirm to continue.'
        : 'Your original remains on time. This replacement will be late. Confirm to continue.')
      el('send').textContent = 'Confirm late replacement'
      return
    }
    sending = true
    el('send').disabled = true
    say('Saving…')
    try {
      const result = await alex.submit(
        { files, comment: el('comment').value.trim() },
        { type: 'irl_review', skills, ...(durable ? {
          attempt_id: editing.id, revision: nextRevision, confirm_late: confirmedLate,
        } : {}) },
      )
      files = []
      if (durable) {
        editing = null
        confirmedLate = false
        knownHistory = false
        setControls()
      }
      el('comment').value = ''
      sending = false
      renderFiles()
      const receipt = result?.receipt === 'received_by_staff' ? 'Received by staff.'
        : result?.receipt === 'transferring' ? 'Transferring to staff.'
        : 'Saved on this device. Staff receipt is pending.'
      say(result?.preview ? 'Preview saved.' : receipt, 'good')
      if (!durable && !result?.preview && config.completion_rule !== 'released_passing') void alex.complete(1, null)
      await refresh()
    } catch (err) {
      sending = false
      renderFiles()
      say('Could not save. ' + (err?.message || String(err)), 'bad')
    }
  }

  // ---------- replies ----------
  function reuse(payload, declared) {
    el('comment').value = payload.comment || ''
    files = (payload.files ?? []).map((file) => ({ mime: '', size: 0, ...file }))
    skills = [...declared]
    renderFiles()
    renderSkills()
    say('Copied into the form. Change what you need, then send it again.')
    el('form').scrollIntoView({ behavior: 'smooth', block: 'start' })
    el('form').scrollTop = 0
  }

  function card(row) {
    const payload = parse(row.submission_json, {})
    const declared = parse(row.skills_json, [])
    const ratings = Object.entries(parse(row.skill_ratings_json, {}))
    const sent = new Date(row.created_at)
    const reviewed = row.status === 'reviewed'
    return h(
      'article',
      { class: 'card' },
      h(
        'div',
        { class: 'head' },
        h(
          'span',
          { class: 'dim small' },
          isNaN(sent)
            ? ''
            : sent.toLocaleString(undefined, {
                dateStyle: 'medium',
                timeStyle: 'short',
              }),
        ),
        h(
          'span',
          { class: 'badge ' + row.status },
          STATUS[row.status] || row.status,
        ),
      ),
      reviewed &&
        h(
          'div',
          { class: 'score' },
          h('b', null, percent(row.score)),
          h('span', { class: 'dim small' }, 'overall'),
        ),
      reviewed &&
        ratings.length > 0 &&
        h(
          'div',
          { class: 'rating' },
          ratings.map(([skill, value]) => [
            h('span', null, skill),
            h(
              'span',
              { class: 'track' },
              h('i', { style: 'width:' + percent(value) }),
            ),
            h('span', { class: 'pct' }, percent(value)),
          ]),
        ),
      row.feedback && h('p', { class: 'quote' }, row.feedback),
      !reviewed &&
        declared.length > 0 &&
        h('p', { class: 'dim small' }, 'To rate: ' + declared.join(', ')),
      payload.comment &&
        h('p', { class: 'dim small' }, 'Your note: ' + payload.comment),
      payload.files?.length > 0 &&
        h(
          'ul',
          { class: 'files' },
          payload.files.map((file) =>
            fileRow(
              { mime: '', size: 0, ...file },
              h(
                'button',
                {
                  type: 'button',
                  class: 'btn sm',
                  onclick: () => download(file),
                },
                'Save',
              ),
            ),
          ),
        ),
      !durable && h(
        'div',
        null,
        h(
          'button',
          {
            type: 'button',
            class: 'btn sm',
            onclick: () => reuse(payload, declared),
          },
          'Change and send again',
        ),
      ),
    )
  }

  function setControls() {
    el('drop').disabled = durable && !editing
    el('skill').disabled = durable && !editing
    el('comment').disabled = durable && !editing
    el('send').hidden = durable && !editing
    const revisionGrants = history.filter(a => a.outcomes?.some(row => row.kind === 'revision_requested'))
    const used = new Set(history.map(a => a.revision_of_attempt_id))
    const nextGrant = revisionGrants.filter(a => !used.has(a.id))
      .map(a => a.outcomes.filter(row => row.kind === 'revision_requested').at(-1))
      .sort((a, b) => Date.parse(b.created_at) - Date.parse(a.created_at))[0]
    const cutoff = Date.parse(published.cutoff_at)
    const extendedCutoff = nextGrant?.new_due_at ? Math.max(cutoff, Date.parse(nextGrant.new_due_at)) : cutoff
    el('start').hidden = !durable || !!editing || !knownHistory
      || (published.max_attempts && history.length >= published.max_attempts + revisionGrants.length)
      || Date.now() > extendedCutoff
    el('start').textContent = history.length ? 'Start another attempt' : 'Start attempt'
    if (durable && !editing && !sending && !knownHistory) say('Loading attempts…')
  }

  function edit(attempt) {
    editing = attempt
    nextRevision = attempt.revisions.length + 1
    confirmedLate = false
    files = []
    el('comment').value = ''
    configure(attempt.config)
    setControls()
    el('send').textContent = nextRevision === 1 ? 'Save submission' : 'Save replacement'
    say(nextRevision > 1 ? 'Choose the complete replacement. Earlier evidence stays in the history.' : 'Choose your evidence.')
  }

  el('start').onclick = async () => {
    el('start').disabled = true
    try {
      edit(await alex.emitEvent('irl_start', { number: history.length + 1 }))
      await refresh()
    } catch (err) {
      say(String(err?.message || err), 'bad')
    } finally {
      el('start').disabled = false
    }
  }

  function attemptCard(attempt) {
    const revisions = attempt.revisions
    const latest = revisions[revisions.length - 1]
    const locked = latest?.receipt === 'replacement_needs_reopen' || !!attempt.review_state || Date.now() > Date.parse(attempt.config.cutoff_at)
    const action = locked ? 'Request replacement' : 'Replace evidence'
    return h('article', { class: 'card' },
      h('h3', null, 'Attempt ' + attempt.number),
      h('b', { class: 'badge' }, STATUS[attempt.review_state || latest?.receipt] || 'Started'),
      h('p', null, attempt.config.prompt),
      h('details', null, h('summary', null, 'Terms at start'),
        h('p', null, attempt.config.accept + ' · ' + attempt.config.max_files + ' files · ' +
          bytes(attempt.config.max_file_bytes) + ' each'),
        h('p', null, gradingTerms(attempt.config)), rubricCriteria(attempt.config)),
      latest && !attempt.review_state && attempt.config.completion_rule === 'released_passing' &&
        h('p', null, 'Submitted · awaiting review'),
      (attempt.outcomes || []).map(row => h('section', null,
        h('b', null, STATUS[row.kind], ' · Evidence revision ' + row.revision),
        row.score != null && h('p', null, 'Score: ' + Math.round(row.score * 100) + '%'),
        h('p', null, row.feedback),
        Object.entries(row.marks || {}).map(([criterionId, levelId]) => {
          const criterion = attempt.config.rubric.find(c => c.id === criterionId)
          const level = criterion?.levels.find(l => l.id === levelId)
          return h('p', null, (criterion?.title || criterionId) + ': ' + (level?.label || levelId))
        }),
        row.new_due_at && h('p', null, 'New due date: ' + new Date(row.new_due_at).toLocaleString()),
        row.correction_reason && h('p', null, 'Correction: ' + row.correction_reason))),
      revisions.map(rev => h('section', null,
        h('b', null, 'Evidence revision ' + rev.number),
        h('p', null, STATUS[rev.receipt], ' · Submitted ', new Date(rev.submitted_at).toLocaleString(),
          attempt.config.due_at && (rev.late ? ' · Late' : ' · On time')),
        rev.received_at && h('p', null, 'Staff received ', new Date(rev.received_at).toLocaleString()),
        rev.comment && h('p', null, rev.comment),
        rev.files.map((file, position) => h('button', { type: 'button', class: 'btn sm', onclick: async () => {
          try {
            const data_b64 = await alex.emitEvent('irl_read_attachment', { attempt_id: attempt.id, revision: rev.number, position })
            download({ ...file, data_b64 })
          } catch (err) { say(String(err?.message || err), 'bad') }
        } }, file.name + ' · ' + bytes(file.size)))
      )),
      attempt.replacement_requested_at && h('p', null, 'Replacement request saved on this device'),
      latest && !(locked && attempt.replacement_requested_at) && h('button', {
        type: 'button', class: 'btn sm', onclick: async () => {
          if (!locked) {
            edit(attempt)
            return
          }
          try {
            await alex.emitEvent('irl_request_replacement', { attempt_id: attempt.id })
            await refresh()
          } catch (err) { say(String(err?.message || err), 'bad') }
        },
      }, action),
    )
  }

  let lastRefresh = 0
  async function refresh(announce) {
    lastRefresh = Date.now()
    try {
      const sequence = ++refreshSequence
      const response = await alex.emitEvent('irl_refresh', {})
      if (sequence !== refreshSequence) return
      const rows = response?.submissions ?? []
      history = response?.attempts ?? []
      knownHistory = true
      const draft = history.find(a => !a.submitted_at)
      if (durable && !editing && draft) edit(draft)
      if (durable && !editing) configure(published)
      setControls()
      const cards = [...history.map(attemptCard), ...rows.map(card)]
      if (response?.progress?.status === 'completed') cards.unshift(h('p', { class: 'badge' }, 'Activity complete'))
      else if (response?.progress?.status === 'submitted') cards.unshift(h('p', null, 'Submitted · completion pending'))
      el('list').replaceChildren(
        ...(cards.length
          ? cards
          : [
              h(
                'p',
                { class: 'empty' },
                'Nothing sent yet. Your work and the reviewer’s reply will show here.',
              ),
            ]),
      )
      if (announce) {
        const waiting = rows.filter((row) => row.status === 'pending').length
        el('refresh').textContent = waiting ? 'No reply yet' : 'Up to date'
        setTimeout(() => (el('refresh').textContent = 'Check for replies'), 2000)
      }
    } catch {
      if (durable || announce) say('Your submissions could not be loaded. Check for replies to retry.', 'bad')
    }
  }
  el('refresh').onclick = () => refresh(true)
  // Replies arrive whenever the reviewer gets to them; the host answers from
  // a local read, so asking again is cheap.
  setInterval(() => {
    if (Date.now() - lastRefresh > POLL_MS - 5000) void refresh()
  }, POLL_MS)

  // ---------- host ----------
  function apply() {
    el('prompt').textContent = config.prompt
    el('prompt').hidden = !config.prompt
    el('accepts').textContent =
      [acceptedWords(), config.max_files && ('up to ' + config.max_files + ' files'),
        bytes(config.max_file_bytes) + ' each'].filter(Boolean).join(' · ')
    skills = [...config.default_skills]
    renderSkills()
    renderFiles()
  }

  function rubricCriteria(content) {
    const rubric = Array.isArray(content.rubric) ? content.rubric : []
    return rubric.map(criterion =>
      h('div', { class: 'card' }, h('b', null, criterion.title),
        h('span', { class: 'dim small' }, ' · weight ' + criterion.weight),
        h('p', null, criterion.description),
        h('ul', null, criterion.levels.map(level => h('li', null,
          level.label + ' (' + percent(level.score) + ')', level.description && ' — ' + level.description)))))
  }

  function gradingTerms(content) {
    const onRelease = content.completion_rule === 'released_passing'
    return [
      onRelease ? 'Complete on a released grade of ' + percent(content.pass_score ?? 0.6) + ' or higher' : 'Complete on submission',
      content.due_at && 'Due ' + content.due_at,
      content.cutoff_at && 'Cut-off ' + content.cutoff_at,
      content.max_attempts && content.max_attempts + (content.max_attempts === 1 ? ' attempt' : ' attempts'),
    ].filter(Boolean).join(' · ')
  }

  function configure(content) {
    config.default_skills = []
    config.prompt = ''
    config.accept = '*/*'
    config.max_file_bytes = 20 * 1024 * 1024
    if (Array.isArray(content.default_skills))
      config.default_skills = content.default_skills.map(String)
    if (typeof content.prompt === 'string') config.prompt = content.prompt
    if (typeof content.accept === 'string') config.accept = content.accept
    if (typeof content.max_file_bytes === 'number')
      config.max_file_bytes = content.max_file_bytes
    config.max_files = content.max_files || (durable ? 5 : null)
    config.completion_rule = content.completion_rule
    const criteria = rubricCriteria(content)
    el('rubric').hidden = !criteria.length
    el('rubric').replaceChildren(h('h2', null, 'Review criteria'), ...criteria)
    el('terms').textContent = gradingTerms(content)
    el('terms').hidden = !el('terms').textContent
    apply()
  }

  alex.onHost((message) => {
    if (message.type !== 'init') return
    durable = message.payload?.durable_review === true
    published = message.payload?.content || {}
    configure(published)
    setControls()
    void refresh()
  })

  apply()
  void alex.ready([])
})()

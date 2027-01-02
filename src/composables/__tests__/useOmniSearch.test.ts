/**
 * Tests for the omni search composable.
 *
 * The composable owns module-scoped refs (singleton state). To isolate
 * tests, we reset the module cache before each test and re-import via
 * dynamic `import()`. The Tauri `invoke` bridge is mocked at module
 * level so tests never hit the real IPC boundary.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { nextTick } from 'vue'

// ── Mock Tauri IPC ─────────────────────────────────────────────────

// `invoke` return value per command is controlled by `mockResults`,
// keyed by command name. Tests set this before triggering a query.
const mockResults: Record<string, unknown> = {}
// Every command name the composable invoked, in order.
const mockInvokedCommands: string[] = []

vi.mock('@tauri-apps/api/event', () => ({ listen: async () => () => {} }))

const invoke = vi.fn(async (cmd: string, _args?: unknown, _options?: unknown) => {
    mockInvokedCommands.push(cmd)
    if (cmd === 'claim_search_pack_offer') {
      const bytes = mockResults.claim_search_pack_offer
      if (bytes) {
        mockResults.claim_search_pack_offer = null
        mockResults.list_settings = [{ key: 'ui.search_pack_offer_seen', current_value: 'true' }]
      }
      return bytes
    }
    if (cmd in mockResults) return mockResults[cmd]
    return []
})
vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args: Parameters<typeof invoke>) => invoke(...args) }))

// ── Test helpers ───────────────────────────────────────────────────

type UseOmniSearch = typeof import('@/composables/useOmniSearch').useOmniSearch

/** Wait longer than the composable's internal debounce (150ms). */
async function waitForDebounce() {
  await new Promise(resolve => setTimeout(resolve, 200))
  await nextTick()
}

/**
 * Load a FRESH module instance so singleton state (isOpen, recents,
 * etc.) is clean per-test.
 */
async function freshUseOmniSearch(): Promise<UseOmniSearch> {
  vi.resetModules()
  const mod = await import('@/composables/useOmniSearch')
  return mod.useOmniSearch
}

beforeEach(() => {
  window.localStorage.removeItem('alexandria:omni-search-recents')
  for (const key of Object.keys(mockResults)) delete mockResults[key]
  vi.mocked(invoke).mockClear()
  mockResults.search_history_list = { searches: [], items: [] }
  mockInvokedCommands.length = 0
})

// ── Tests ──────────────────────────────────────────────────────────

describe('useOmniSearch', () => {
  function enablePreview(state = 'ready') {
    mockResults.list_settings = [{ key: 'ui.search_pack_offer_seen', current_value: 'false' }]
    mockResults.claim_search_pack_offer = state === 'absent' ? 135_137_323 : null
  }

  const typoResult = {
    used_meaning: true,
    hits: [
      { kind: 'skill', id: 's', title: 'Geometry', layer: 'meaning' },
      { kind: 'course', id: 'c', title: 'Geometry puzzles', layer: 'keyword' },
    ],
    corrected_query: 'Geometry',
  }

  it('publishes the fused order and correction, then passes the original query to Jev without provenance', async () => {
    enablePreview()
    mockResults.list_courses = [{ id: 'c', title: 'Geometry puzzles' }]
    mockResults.list_skills = [{ id: 'other:skill', name: 'Substring' }]
    mockResults.meaning_search = typoResult
    const s = (await freshUseOmniSearch())()
    s.open()
    s.setQuery('Geomtery')
    await waitForDebounce()
    expect(s.visibleItems.value.map(item => [item.id, item.meaning])).toEqual([['skill:s', true], ['course:c', undefined]])
    expect(s.correctedQuery.value).toBe('Geometry')
    expect(s.query.value).toBe('Geomtery')
    expect(invoke).toHaveBeenCalledWith('meaning_search', {
      query: 'Geomtery', substrings: [{ kind: 'skill', id: 'other:skill', title: 'Substring' }],
    }, expect.anything())
    expect(invoke).toHaveBeenCalledWith('decision_search', {
      query: 'Geomtery', candidates: [
        { id: 'skill:s', title: 'Geometry', description: '' },
        { id: 'course:c', title: 'Geometry puzzles', description: '' },
      ],
    }, expect.anything())
    expect(s.select()).toBe('/skills/s')
    expect(invoke).toHaveBeenCalledWith('search_history_record', { query: 'Geomtery', item: { id: 'skill:s', kind: 'skill', route: '/skills/s', title: 'Geometry' } }, expect.anything())
    expect(s.correctedQuery.value).toBeNull()
  })

  it.each([false, true])('applies late Jev ranks only before navigation (navigated=%s)', async navigated => {
    enablePreview()
    mockResults.list_courses = [{ id: 'c', title: 'Geometry puzzles' }]
    mockResults.meaning_search = typoResult
    let finish!: (ranks: unknown) => void
    mockResults.decision_search = new Promise(resolve => { finish = resolve })
    const s = (await freshUseOmniSearch())()
    s.open()
    s.setQuery('Geomtery')
    await waitForDebounce()
    if (navigated) s.navigate(1)
    finish({ 'course:c': { probabilities: { relevant: 1 } } })
    await new Promise(done => setTimeout(done, 0))
    const ids = s.results.value.map(item => item.id)
    expect(ids).toEqual(navigated ? ['skill:s', 'course:c'] : ['course:c', 'skill:s'])
    expect(s.results.value.find(item => item.id === 'skill:s')?.meaning).toBe(true)
    expect(s.select()).toBe('/courses/c')
  })

  it.each(['absent', 'downloading', 'damaged', 'wrong_revision'])('preserves keyword and substring results when the pack is %s', async state => {
    enablePreview(state)
    mockResults.list_skills = [{ id: 's', name: 'Substring' }]
    mockResults.keyword_search = [{ kind: 'catalog', id: 'k', title: 'Keyword' }]
    mockResults.meaning_search = { used_meaning: false, corrected_query: null, hits: [] }
    const s = (await freshUseOmniSearch())()
    s.open()
    s.setQuery('x')
    await waitForDebounce()
    expect(s.visibleItems.value.map(item => [item.id, item.meaning])).toEqual([['catalog:k', undefined], ['skill:s', undefined]])
    expect(s.loading.value).toBe(false)
    expect(s.correctedQuery.value).toBeNull()
    expect(!!s.packOffer.value).toBe(state === 'absent')
  })

  it('never invokes meaning search or offers the pack with the production registry', async () => {
    mockResults.list_settings = []
    mockResults.meaning_search = typoResult
    const s = (await freshUseOmniSearch())()
    s.open()
    s.setQuery('Geomtery')
    await waitForDebounce()
    expect(mockInvokedCommands).not.toContain('meaning_search')
    expect(mockInvokedCommands).not.toContain('claim_search_pack_offer')
    expect(s.packOffer.value).toBeNull()
  })

  it.each(['navigate', 'retype', 'close', 'failure'] as const)('keeps pending meaning work from replacing the current selection after %s', async action => {
    enablePreview()
    let resolve!: (result: typeof typoResult) => void
    let reject!: (err: Error) => void
    mockResults.meaning_search = new Promise((ok, fail) => { resolve = ok; reject = fail })
    mockResults.keyword_search = [{ kind: 'skill', id: 'k', title: 'Keyword' }]
    mockResults.list_skills = [{ id: 's', name: 'Substring' }]
    const s = (await freshUseOmniSearch())()
    s.open()
    s.setQuery('Geomtery')
    await waitForDebounce()
    expect(s.visibleItems.value[0]?.title).toBe('Keyword')
    expect(s.loading.value).toBe(false)
    if (action === 'navigate') s.navigate(1)
    if (action === 'retype') s.setQuery('next')
    if (action === 'close') s.close()
    if (action === 'failure') reject(new Error('unavailable'))
    else resolve(typoResult)
    await new Promise(done => setTimeout(done, 0))
    expect(s.correctedQuery.value).toBeNull()
    expect(s.visibleItems.value.find(item => item.meaning)).toBeUndefined()
    if (action === 'navigate') expect(s.select()).toBe('/skills/s')
    s.close()
  })

  it.each(['dismiss', 'close'])('remembers the offer after %s and restart, while another profile can see it', async action => {
    enablePreview('absent')
    const s = (await freshUseOmniSearch())()
    s.open()
    await vi.waitFor(() => expect(s.packOffer.value?.bytes).toBe(135_137_323))
    if (action === 'dismiss') s.dismissPackOffer()
    s.close()
    const reopened = (await freshUseOmniSearch())()
    reopened.open()
    await new Promise(done => setTimeout(done, 0))
    expect(reopened.packOffer.value).toBeNull()
    expect(mockInvokedCommands.filter(cmd => cmd === 'claim_search_pack_offer')).toHaveLength(1)
    reopened.close()
    enablePreview('absent') // Open a fresh profile database on the same device.
    const other = (await freshUseOmniSearch())()
    other.open()
    await vi.waitFor(() => expect(other.packOffer.value?.stage).toBe('available'))
  })

  it('shows keyword hits in rank order before substring hits and checks the merged candidates', async () => {
    mockResults.keyword_search = [
      { kind: 'course', id: 'c', title: 'Graph theory' },
      { kind: 'skill', id: 's', title: 'Graph traversal' },
    ]
    mockResults.list_courses = [{ id: 'c', title: 'Graph theory' }]
    mockResults.list_skills = [{ id: 'extra', name: 'Paragraphs' }]
    const s = (await freshUseOmniSearch())()
    s.setQuery('graph')
    await waitForDebounce()
    const expected = ['course:c', 'skill:s', 'skill:extra']
    expect(s.visibleItems.value.map(item => item.id)).toEqual(expected)
    expect(s.groupedItems.value.flatMap(group => group.items.map(item => item.id))).toEqual(expected)
    expect(invoke).toHaveBeenCalledWith('decision_search', {
      query: 'graph', candidates: [
        { id: 'course:c', title: 'Graph theory', description: '' },
        { id: 'skill:s', title: 'Graph traversal', description: '' },
        { id: 'skill:extra', title: 'Paragraphs', description: '' },
      ],
    }, expect.anything())
  })

  it('finds announced courses before installation and opens a shared course route only once', async () => {
    mockResults.keyword_search = [
      { kind: 'catalog', id: 'remote', title: 'Remote course' },
      { kind: 'catalog', id: 'local', title: 'Local course' },
      { kind: 'course', id: 'local', title: 'Local course' },
    ]
    mockResults.list_courses = [{ id: 'local', title: 'Local course' }]
    const s = (await freshUseOmniSearch())()
    s.setQuery('rem loc')
    await waitForDebounce()
    expect(s.visibleItems.value.map(item => item.route)).toEqual(['/courses/remote', '/courses/local'])
  })

  it('keeps substring results usable while keyword search is pending or unavailable', async () => {
    let reject!: (error: Error) => void
    mockResults.keyword_search = new Promise((_, fail) => { reject = fail })
    mockResults.list_courses = [{ id: 'c', title: 'Micrographs' }]
    const s = (await freshUseOmniSearch())()
    s.setQuery('graph')
    await waitForDebounce()
    const fallback = [{ id: 'course:c', type: 'course', title: 'Micrographs', route: '/courses/c', subtitle: undefined, cover: { id: 'c', title: 'Micrographs' } }]
    expect(s.loading.value).toBe(false)
    expect(s.visibleItems.value).toEqual(fallback)
    reject(new Error('index unavailable'))
    await vi.waitFor(() => expect(mockInvokedCommands).toContain('decision_search'))
    expect(s.visibleItems.value).toEqual(fallback)
    expect(s.groupedItems.value.map(group => group.type)).toEqual(['bestMatches'])
  })

  it('applies optional relevance scores to the merged local results', async () => {
    mockResults.keyword_search = [{ kind: 'skill', id: 'algebra', title: 'Algebra' }]
    mockResults.list_courses = [{ id: 'geo', title: 'Geometry' }]
    mockResults.decision_search = { 'course:geo': { probabilities: { relevant: 1 } } }
    const s = (await freshUseOmniSearch())()
    s.setQuery('geo')
    await waitForDebounce()
    expect(s.visibleItems.value.map(item => item.id)).toEqual(['course:geo', 'skill:algebra'])
  })

  it('discards a late keyword result after the learner types another query', async () => {
    let resolve!: (hits: unknown[]) => void
    mockResults.keyword_search = new Promise(done => { resolve = done })
    mockResults.list_skills = [{ id: 'one', name: 'Graphs' }]
    const s = (await freshUseOmniSearch())()
    s.setQuery('graph')
    await waitForDebounce()
    mockResults.keyword_search = []
    mockResults.list_skills = [{ id: 'two', name: 'Painting' }]
    s.setQuery('paint')
    resolve([{ kind: 'skill', id: 'late', title: 'Linear algebra' }])
    await waitForDebounce()
    expect(s.visibleItems.value.map(item => item.id)).toEqual(['skill:two'])
  })

  it('starts closed, empty', async () => {
    const s = (await freshUseOmniSearch())()
    expect(s.isOpen.value).toBe(false)
    expect(s.query.value).toBe('')
    expect(s.visibleItems.value).toEqual([])
    expect(s.selectedIndex.value).toBe(0)
  })

  it('open() / close() toggle isOpen and reset state on close', async () => {
    const s = (await freshUseOmniSearch())()
    s.open()
    expect(s.isOpen.value).toBe(true)

    s.setQuery('foo')
    expect(s.query.value).toBe('foo')

    s.close()
    expect(s.isOpen.value).toBe(false)
    expect(s.query.value).toBe('')
    expect(s.selectedIndex.value).toBe(0)
  })

  it('empty query shows recents (empty by default)', async () => {
    const s = (await freshUseOmniSearch())()
    s.open()
    expect(s.visibleItems.value).toEqual([])
  })

  it('debounces queries and merges results across domains', async () => {
    // Arrange backend responses per command
    mockResults['list_skills'] = [
      {
        id: 'sk1',
        name: 'Graph Algorithms',
        description: null,
        subject_id: 'sub1',
        subject_name: 'Algorithms',
        subject_field_id: 'fld1',
        subject_field_name: 'CS',
        bloom_level: 'analyze',
        prerequisite_count: 2,
        dependent_count: 1,
        created_at: null,
      },
    ]
    mockResults['list_courses'] = [
      {
        id: 'c1',
        title: 'Graphs 101',
        description: null,
        author_address: 'addr_test1...',
        author_name: 'Dr. Vasquez',
        content_cid: null,
        thumbnail_cid: null,
        thumbnail_svg: null,
        tags: null,
        skill_ids: null,
        version: 1,
        status: 'published',
        published_at: null,
        on_chain_tx: null,
        created_at: '2026-01-01',
        updated_at: '2026-01-01',
      },
    ]
    mockResults['search_catalog'] = []
    mockResults['classroom_list'] = []

    const s = (await freshUseOmniSearch())()
    s.open()
    s.setQuery('graph')

    // Before debounce: query is set but results not populated yet
    expect(s.query.value).toBe('graph')
    expect(s.visibleItems.value).toEqual([])

    await waitForDebounce()

    const items = s.visibleItems.value
    expect(items.length).toBeGreaterThan(0)
    expect(items.some(i => i.type === 'skill' && i.title === 'Graph Algorithms')).toBe(true)
    expect(items.some(i => i.type === 'course' && i.title === 'Graphs 101')).toBe(true)
    // The retired governance domain is never queried.
    expect(mockInvokedCommands).toContain('list_skills')
    expect(mockInvokedCommands).not.toContain('list_daos')
  })

  it('filters `list_courses` client-side (backend has no search param)', async () => {
    mockResults['list_courses'] = [
      { id: 'a', title: 'Algorithms', description: null, author_address: 'x', author_name: null, content_cid: null, thumbnail_cid: null, thumbnail_svg: null, tags: null, skill_ids: null, version: 1, status: 'published', published_at: null, on_chain_tx: null, created_at: '', updated_at: '' },
      { id: 'b', title: 'UX Design', description: null, author_address: 'x', author_name: null, content_cid: null, thumbnail_cid: null, thumbnail_svg: null, tags: null, skill_ids: null, version: 1, status: 'published', published_at: null, on_chain_tx: null, created_at: '', updated_at: '' },
    ]

    const s = (await freshUseOmniSearch())()
    s.open()
    s.setQuery('algorithms')
    await waitForDebounce()

    const courses = s.visibleItems.value.filter(i => i.type === 'course')
    expect(courses).toHaveLength(1)
    expect(courses[0]!.title).toBe('Algorithms')
  })

  it('ranks one list by how well each title matches, whatever the kind', async () => {
    mockResults.list_skills = [{ id: 's1', name: 'Sorting' }]
    mockResults.list_courses = [
      { id: 'c1', title: 'Resorting to proofs' }, { id: 'c2', title: 'Sorting' }, { id: 'c3', title: 'Advanced sorting' },
    ]
    mockResults.classroom_list = [{ id: 'r1', name: 'Tuesday group', description: 'sorting practice' }]
    mockResults.notes_page = { notes: [{ id: 'n1', heading: 'Sorting quickly', course_title: null }], next_cursor: null }
    mockResults.search_people = [{ did: 'did:key:z1', username: 'sorting_sam', display_name: 'Sam', bio: null, avatar_cid: null }]
    const s = (await freshUseOmniSearch())()
    s.open()
    s.setQuery('sorting')
    await waitForDebounce()
    expect(s.visibleItems.value.map(item => item.id)).toEqual([
      'skill:s1', 'course:c2', 'note:n1', 'course:c3', 'course:c1', 'classroom:r1', 'person:did:key:z1',
    ])
    // The search found a note and a person, so nothing outside the app is asked about it.
    expect(mockInvokedCommands).not.toContain('decision_search')
  })

  it('never remembers opening a note or a person, or what was typed to find them', async () => {
    mockResults.notes_page = { notes: [{ id: 'n1', heading: 'Private thought', course_title: 'Graphs' }], next_cursor: null }
    mockResults.search_people = [{ did: 'did:key:z1', username: 'pri', display_name: null, bio: null, avatar_cid: null }]
    const use = await freshUseOmniSearch()
    for (const [index, route] of [[0, '/learning/notebook?note=n1'], [1, '/u/did:key:z1']] as const) {
      const s = use()
      s.open()
      s.setQuery('private')
      await waitForDebounce()
      expect(s.selectAt(index)).toBe(route)
    }
    expect(mockInvokedCommands).not.toContain('search_history_record')
  })

  it('offers the next lesson to continue, and finds lessons and pages before the search has answered', async () => {
    mockResults.list_courses = [{ id: 'c1', title: 'Graph search' }]
    mockResults.list_enrollments = [{ id: 'e1', course_id: 'c1', status: 'active', completed_at: null, last_element_id: 'l1' }]
    mockResults.list_course_timings = [{ course_id: 'c1', progress: { enrollment_id: 'e1', started: true, completed: false, next_element_id: 'l2', next_element_title: 'Depth first' } }]
    mockResults.lesson_titles = [{ id: 'l2', title: 'Depth first', course_id: 'c1', course_title: 'Graph search' }]
    const s = (await freshUseOmniSearch())()
    s.open()
    await vi.waitFor(() => expect(s.visibleItems.value[0]).toMatchObject({ title: 'Depth first', subtitle: 'Graph search', route: '/learn/c1?element=l2' }))
    s.setQuery('dep')
    expect(s.visibleItems.value.map(item => item.route)).toEqual(['/learn/c1?element=l2'])
    s.setQuery('goals')
    expect(s.visibleItems.value.map(item => item.route)).toEqual(['/goals'])
  })

  it('opens what a remembered page is called now, and drops one this device no longer has', async () => {
    const row = (id: string) => ({ id, kind: 'page', title: 'Old name', subtitle: null, icon: null, route: '/old', used_at: 1 })
    mockResults.search_history_list = { searches: [], items: [row('page:guardian-alerts'), row('page:goals')] }
    const s = (await freshUseOmniSearch())()
    s.open()
    await vi.waitFor(() => expect(s.visibleItems.value.map(item => [item.title, item.route])).toEqual([['Goals', '/goals']]))
  })

  it('keeps rows in place once the highlight has moved, and adds later finds below', async () => {
    let finish!: (rows: unknown) => void
    mockResults.list_skills = new Promise(done => { finish = done })
    const s = (await freshUseOmniSearch())()
    s.open()
    s.setQuery('set')
    const before = s.visibleItems.value.map(item => item.id)
    expect(before).toContain('page:settings')
    s.navigate(1)
    await waitForDebounce()
    finish([{ id: 'sets', name: 'Set' }])
    await vi.waitFor(() => expect(s.visibleItems.value.map(item => item.id)).toEqual([...before, 'skill:sets']))
  })

  it('stays shut while an assessment or interview is open', async () => {
    const s = (await freshUseOmniSearch())()
    s.open()
    s.setBlocked(true)
    expect(s.isOpen.value).toBe(false)
    s.open('commands')
    expect(s.isOpen.value).toBe(false)
    s.setBlocked(false)
    s.open('commands')
    expect(s.mode.value).toBe('commands')
  })

  describe('commands', () => {
    async function withCommands(...ids: string[]) {
      const use = await freshUseOmniSearch()
      const { provideCommands } = await import('@/composables/useCommands')
      const run = vi.fn()
      const setTheme = vi.fn()
      provideCommands(() => [
        ...ids.map(id => ({ id, title: id, words: id === 'Settings' ? 'preferences' : '', group: 'App', icon: 'x', run: () => run(id) })),
        {
          id: 'theme', title: 'Change theme…', group: 'Settings', icon: 'x',
          run: { placeholder: 'Filter options', choices: () => ['Light', 'Dark'].map(title => ({ id: title, title, run: () => setTheme(title) })) },
        },
      ])
      return { s: use(), run, setTheme }
    }
    const titles = (s: ReturnType<UseOmniSearch>) => s.visibleItems.value.map(row => row.title)

    it('typing > moves to commands, finds one by its other words, and empty Backspace goes back', async () => {
      const { s, run } = await withCommands('Settings', 'Help')
      s.open()
      s.setQuery('> pref')
      expect([s.mode.value, s.query.value, titles(s)]).toEqual(['commands', 'pref', ['Settings']])
      const outcome = s.select()
      expect(s.isOpen.value).toBe(false)
      ;(outcome as () => void)()
      expect(run).toHaveBeenCalledWith('Settings')
      s.open('commands')
      s.back()
      expect(s.mode.value).toBe('go')
    })

    it('asks which in a second step, and goes back to the commands as they were', async () => {
      const { s, setTheme } = await withCommands('Help', 'Theatre')
      s.open('commands')
      s.setQuery('the')
      s.navigate(1)
      expect(titles(s)[s.selectedIndex.value]).toBe('Change theme…')
      expect(s.select()).toBeNull()
      expect(titles(s)).toEqual(['Light', 'Dark'])
      s.setQuery('da')
      expect(titles(s)).toEqual(['Dark'])
      s.back()
      expect([s.query.value, s.selectedIndex.value]).toEqual(['the', 1])
      s.select()
      s.navigate(1)
      ;(s.select() as () => void)()
      expect(setTheme).toHaveBeenCalledWith('Dark')
    })

    it('leads with the last three used, and sends nothing to the backend', async () => {
      const { s } = await withCommands('A', 'B', 'C', 'D')
      for (const id of ['A', 'B', 'C', 'D', 'B']) {
        s.open('commands')
        s.selectAt(s.visibleItems.value.findIndex(row => row.id === id))
      }
      s.open('commands')
      expect(s.groupedItems.value[0]).toMatchObject({ type: 'recentlyUsed' })
      expect(titles(s).slice(0, 4)).toEqual(['B', 'D', 'C', 'A'])
      invoke.mockClear()
      s.setQuery('a secret')
      await waitForDebounce()
      expect(mockInvokedCommands).not.toContain('search_history_record')
      expect(mockInvokedCommands).not.toContain('keyword_search')
    })
  })

  it('navigate() wraps around with up/down', async () => {
    mockResults['list_skills'] = [
      { id: 's1', name: 'A', description: null, subject_id: null, subject_name: null, subject_field_id: null, subject_field_name: null, bloom_level: 'apply', prerequisite_count: 0, dependent_count: 0, created_at: null },
      { id: 's2', name: 'B', description: null, subject_id: null, subject_name: null, subject_field_id: null, subject_field_name: null, bloom_level: 'apply', prerequisite_count: 0, dependent_count: 0, created_at: null },
      { id: 's3', name: 'C', description: null, subject_id: null, subject_name: null, subject_field_id: null, subject_field_name: null, bloom_level: 'apply', prerequisite_count: 0, dependent_count: 0, created_at: null },
    ]

    const s = (await freshUseOmniSearch())()
    s.open()
    s.setQuery('x')
    await waitForDebounce()

    expect(s.visibleItems.value.length).toBe(3)
    expect(s.selectedIndex.value).toBe(0)

    s.navigate(1)
    expect(s.selectedIndex.value).toBe(1)
    s.navigate(1)
    expect(s.selectedIndex.value).toBe(2)
    s.navigate(1)
    expect(s.selectedIndex.value).toBe(0) // wrap forward
    s.navigate(-1)
    expect(s.selectedIndex.value).toBe(2) // wrap backward
  })

  it('select() returns the current item route and persists it to recents', async () => {
    mockResults['list_skills'] = [
      {
        id: 'sk-graph',
        name: 'Graph Theory',
        description: null,
        subject_id: 'dm',
        subject_name: 'Discrete Math',
        subject_field_id: 'math',
        subject_field_name: 'Math',
        bloom_level: 'analyze',
        prerequisite_count: 0,
        dependent_count: 0,
        created_at: null,
      },
    ]

    const s = (await freshUseOmniSearch())()
    s.open()
    s.setQuery('graph')
    await waitForDebounce()

    const storageWrite = vi.spyOn(Storage.prototype, 'setItem')
    const route = s.select()
    expect(route).toBe('/skills/sk-graph')
    // Palette closes after select
    expect(s.isOpen.value).toBe(false)

    expect(invoke).toHaveBeenCalledWith('search_history_record', {
      query: 'graph',
      item: { id: 'skill:sk-graph', kind: 'skill', title: 'Graph Theory', subtitle: 'Analyze · Discrete Math', route: '/skills/sk-graph' },
    }, expect.anything())
    expect(storageWrite).not.toHaveBeenCalled()
    storageWrite.mockRestore()
  })

  it('setQuery("") clears results and cancels pending fetch', async () => {
    mockResults['list_skills'] = [
      { id: 's1', name: 'A', description: null, subject_id: null, subject_name: null, subject_field_id: null, subject_field_name: null, bloom_level: 'apply', prerequisite_count: 0, dependent_count: 0, created_at: null },
    ]

    const s = (await freshUseOmniSearch())()
    s.open()
    s.setQuery('a')
    s.setQuery('') // immediately clear

    await waitForDebounce()

    expect(s.query.value).toBe('')
    // Only recents would show here; recents are empty in this test
    expect(s.visibleItems.value).toEqual([])
  })

  describe('remembered rows', () => {
    const searches = Array.from({ length: 10 }, (_, i) => ({ id: 'q' + i, surface: 'omni', query: 'Search ' + i, used_at: 1000 - i }))
    const items = Array.from({ length: 4 }, (_, i) => ({ id: 'skill:' + i, kind: 'skill', title: 'Skill ' + i, subtitle: null, icon: null, route: '/skills/' + i, used_at: 900 - i }))
    const titles = (s: ReturnType<UseOmniSearch>) => s.visibleItems.value.map(row => row.title)

    async function openWithHistory() {
      mockResults.search_history_list = { searches, items }
      const s = (await freshUseOmniSearch())()
      s.open()
      await vi.waitFor(() => expect(s.visibleItems.value).toHaveLength(11))
      return s
    }

    it('remove deletes one row, the next kept row fills its group and the highlight stays on the next row', async () => {
      const s = await openWithHistory()
      s.highlight(5)
      await s.remove()
      expect(invoke).toHaveBeenCalledWith('search_history_delete', { id: 'q2' }, expect.anything())
      expect(titles(s).slice(3)).toEqual(['Search 0', 'Search 1', 'Search 3', 'Search 4', 'Search 5', 'Search 6', 'Search 7', 'Search 8'])
      expect(s.selectedIndex.value).toBe(5)
      expect(s.announcement.value).toEqual({ kind: 'removed', title: 'Search 2' })
      s.highlight(2)
      await s.remove()
      expect(invoke).toHaveBeenCalledWith('search_history_delete', { id: 'skill:2' }, expect.anything())
      expect(titles(s).slice(0, 3)).toEqual(['Skill 0', 'Skill 1', 'Skill 3'])
      // The last row, with none kept to follow it: the highlight moves to the previous one.
      for (const left of [10, 9]) {
        s.highlight(10)
        await s.remove()
        expect(s.visibleItems.value).toHaveLength(left === 10 ? 11 : 10)
      }
      expect(s.selectedIndex.value).toBe(9)
    })

    it('Clear all empties both groups, and Undo inside the window restores exactly the cleared rows', async () => {
      const s = await openWithHistory()
      mockResults.search_history_clear = { searches, items }
      await s.clearAll()
      expect(s.visibleItems.value).toEqual([])
      expect(s.undoAvailable.value).toBe(true)
      expect(s.announcement.value).toEqual({ kind: 'cleared' })
      mockResults.search_history_list = { searches, items }
      await s.undo()
      expect(invoke).toHaveBeenCalledWith('search_history_restore', { history: { searches, items } }, expect.anything())
      // The rows go back as plain data, exactly as clear returned them, not as reactive proxies.
      const restoreArgs = invoke.mock.calls.find(([cmd]) => cmd === 'search_history_restore')![1]
      expect(() => structuredClone(restoreArgs)).not.toThrow()
      expect(s.undoAvailable.value).toBe(false)
      await vi.waitFor(() => expect(s.visibleItems.value).toHaveLength(11))
    })

    it('Undo after the window restores nothing', async () => {
      const s = await openWithHistory()
      vi.useFakeTimers()
      try {
        mockResults.search_history_clear = { searches, items }
        await s.clearAll()
        vi.advanceTimersByTime(6000)
        expect(s.undoAvailable.value).toBe(false)
        await s.undo()
      } finally {
        vi.useRealTimers()
      }
      expect(mockInvokedCommands).not.toContain('search_history_restore')
    })

    it('Undo after the palette closes restores nothing', async () => {
      const s = await openWithHistory()
      mockResults.search_history_clear = { searches, items }
      await s.clearAll()
      s.close()
      expect(s.undoAvailable.value).toBe(false)
      await s.undo()
      s.open()
      await s.undo()
      expect(mockInvokedCommands).not.toContain('search_history_restore')
    })

    it('removal applies only to remembered rows, never to search results', async () => {
      mockResults.list_skills = [{ id: 's1', name: 'A', description: null, subject_id: null, subject_name: null, subject_field_id: null, subject_field_name: null, bloom_level: 'apply', prerequisite_count: 0, dependent_count: 0, created_at: null }]
      const s = await openWithHistory()
      s.setQuery('zq')
      await waitForDebounce()
      await s.remove()
      expect(mockInvokedCommands).not.toContain('search_history_delete')
      expect(s.visibleItems.value).toHaveLength(1)
    })
  })
})

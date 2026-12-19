<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, useId, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { atlasLayout, edgePaths as sortEdgePaths, MAP_HEIGHT, NODE_HEIGHT, NODE_WIDTH, REGION_HEADING_BOX, REGION_WIDTH, regionCamera, type EdgeShape, type NodeBox } from './atlasLayout'
import { atlasFieldColor, createAtlasPresenter } from './atlasPresentation'
import AtlasNodeLayer from './AtlasNodeLayer.vue'
import AtlasSearch, { type AtlasSearchResult } from './AtlasSearch.vue'
import { vRovingToolbar } from './rovingToolbar'
import { useExplorerWeb } from './useExplorerWeb'
import WebGraphDot from './WebGraphDot.vue'
import WebGraphLines from './WebGraphLines.vue'
import WebGraphNames from './WebGraphNames.vue'
import WebGraphDots from './WebGraphDots.vue'
import type { WebPoint } from '@/utils/webGeometry'
import { animateMotion, motionDuration, useMotion } from '@/composables/useMotion'
import { useKeyboardShortcuts } from '@/composables/useKeyboardShortcuts'
import type { SkillGraphView } from '@/composables/useSkillGraphView'
import { BLOOM_ORDER, bloomRank } from '@/utils/bloom'
import BloomSteps from './BloomSteps.vue'
import { ATLAS_DEPTHS, createAtlasViewState, isAtlasDepth, type AtlasCamera, type AtlasViewState } from '@/utils/skillAtlasView'
import { isBloomRank, type AtlasField, type AtlasModel, type AtlasNode, type SkillRelationType } from '@/utils/skillAtlas'
import type { AtlasFeedback } from '@/composables/useSkillAtlas'

const props = withDefaults(defineProps<{
  model: AtlasModel
  view: AtlasViewState
  viewMode?: SkillGraphView
  feedback?: AtlasFeedback | null
  reducedMotion?: boolean
  /**
   * The Simple view's dot positions: the resting layout with any dragged dots,
   * shared by every surface (`useSkillAtlas().webPositions`). The owner
   * stores `web-drag` and clears dragged dots on `web-reset`. Without it the
   * explorer lays the model out and keeps drags itself.
   */
  webPositions?: ReadonlyMap<string, WebPoint> | null
  /**
   * Fill the owner's height as one screen: on desktop the list sits beside
   * the graph and each scrolls on its own; on a phone the list is a bottom
   * sheet over the graph, closed at first.
   */
  fill?: boolean
}>(), { viewMode: 'simple', webPositions: null, fill: false })
const emit = defineEmits<{
  'update:view': [view: AtlasViewState]; 'update:viewMode': [mode: SkillGraphView]; 'open-skill': [id: string]; 'learn-skill': [id: string]; 'feedback-consumed': [revision: number]
  'web-drag': [positions: ReadonlyMap<string, WebPoint>]; 'web-reset': []
}>()
const { t, locale } = useI18n()
const present = createAtlasPresenter(t)
const id = useId()
const { reduced: systemReducedMotion } = useMotion()
const motionReduced = computed(() => props.reducedMotion === true || systemReducedMotion.value)
const highlightedIds = ref<readonly string[]>([])
const feedbackRevision = ref<number | null>(null)
let seenFeedbackRevision = props.feedback?.revision ?? -1
let feedbackTimer: ReturnType<typeof setTimeout> | undefined
function finishFeedback(): void {
  if (feedbackTimer !== undefined) clearTimeout(feedbackTimer)
  feedbackTimer = undefined
  highlightedIds.value = []
  const revision = feedbackRevision.value
  feedbackRevision.value = null
  if (revision !== null) emit('feedback-consumed', revision)
}
function visibilityChanged(): void { if (document.visibilityState === 'hidden') finishFeedback() }
watch(() => props.feedback, feedback => {
  if (feedback && feedback.revision <= seenFeedbackRevision) return
  finishFeedback()
  if (!feedback) return
  seenFeedbackRevision = feedback.revision
  viewAnnouncement.value = ''
  if (document.visibilityState === 'hidden') { emit('feedback-consumed', feedback.revision); return }
  highlightedIds.value = [...new Set([...feedback.earnedIds, ...feedback.improvedIds])]
  feedbackRevision.value = feedback.revision
  // Same token as the atlas-evidence animation, so the highlight is never cut short.
  feedbackTimer = setTimeout(finishFeedback, motionDuration('reveal'))
})
onMounted(() => {
  // A remount is navigation, never a new achievement. The shared owner also expires feedback.
  if (props.feedback) emit('feedback-consumed', props.feedback.revision)
  document.addEventListener('visibilitychange', visibilityChanged)
})
onBeforeUnmount(() => {
  finishFeedback()
  document.removeEventListener('visibilitychange', visibilityChanged)
})
const layout = computed(() => atlasLayout(props.model))
// Filling the screen on a phone, the list is a bottom sheet that starts closed.
const listStartsOpen = () => !(props.fill && (window.matchMedia?.('(max-width: 700px)').matches ?? false))
const listOpen = ref(listStartsOpen())
watch(() => props.fill, () => { listOpen.value = listStartsOpen() })
const nodesById = computed(() => props.model.nodeById)
// One computed per view field: a pan replaces the view object, and only what
// reads the camera should recompute (a computed whose value is unchanged
// does not wake its dependents).
const selectedId = computed(() => props.view.selectedSkillId)
const neighborhood = computed(() => props.view.neighborhood)
const neighborhoodDepth = computed(() => props.view.neighborhoodDepth)
const rawQuery = computed(() => props.view.query)
const bloomEmphasis = computed(() => props.view.bloomEmphasis)
const focusedFieldId = computed(() => props.view.focusedFieldId)
const selected = computed(() => nodesById.value.get(selectedId.value ?? ''))
// In Simple the inspector floats over the map's end edge: a skill selected under it slides clear.
watch([selectedId, () => props.view.inspectorCollapsed], ([skillId]) => {
  if (skillId) void nextTick(() => web.revealClear(skillId, inspectorCover()))
}, { flush: 'post' })
const fieldFocused = computed(() => focusedFieldId.value !== null || props.view.unassignedFocused)
const overview = computed(() => !fieldFocused.value && props.view.camera === null)
const displayOpen = ref(false)
const viewport = ref<HTMLElement>()
/** A zero-height strip across the viewport: its width is the map's. */
const widthProbe = ref<HTMLElement>()
const width = ref(800)
const height = MAP_HEIGHT
/** How far one arrow press moves the Detailed map, in map units. */
const PAN_STEP = 180
let resizeObserver: ResizeObserver | undefined
onMounted(() => {
  if (widthProbe.value && typeof ResizeObserver !== 'undefined') {
    resizeObserver = new ResizeObserver(entries => { width.value = Math.max(280, entries[0]?.contentRect.width ?? 800) })
    resizeObserver.observe(widthProbe.value)
  }
})
onBeforeUnmount(() => resizeObserver?.disconnect())
// Two views. Simple is the web graph (`useWebGraph`, through the
// `useExplorerWeb` adapter): every skill a dot, hence the `web` names below.
// Detailed is the card map with its own camera.
const webMode = computed(() => props.viewMode === 'simple')
const detailedMode = computed(() => !webMode.value)

/** Where each node's element sits on the canvas, in the current view. */
const nodeBoxes = computed(() => {
  if (web.nodeBoxes.value) return web.nodeBoxes.value
  const boxes = new Map<string, NodeBox>()
  for (const [skillId, point] of layout.value.positions) boxes.set(skillId, { x: point.x, y: point.y, width: NODE_WIDTH, height: NODE_HEIGHT })
  return boxes
})
const focusedRegion = computed(() => layout.value.regions.find(region => region.field.id === focusedFieldId.value))
const camera = computed<AtlasCamera>(() => props.view.camera ?? regionCamera(focusedRegion.value ?? { x: 0, y: 0 }, width.value))
interface MapRect { left: number; top: number; right: number; bottom: number }
/** The map rectangle, in map units, that a box of this many pixels shows around a camera. */
function rectAround(at: AtlasCamera, pixelWidth: number, pixelHeight: number): MapRect {
  const w = pixelWidth / at.zoom / 2, h = pixelHeight / at.zoom / 2
  return { left: at.x - w, top: at.y - h, right: at.x + w, bottom: at.y + h }
}
function overlaps(rect: MapRect, left: number, top: number, right: number, bottom: number): boolean {
  return right >= rect.left && left <= rect.right && bottom >= rect.top && top <= rect.bottom
}
/** The part of the map on screen. Only nodes on it take focus or reach assistive technology. */
const visibleRect = computed(() => rectAround(camera.value, width.value, height))
function onScreen(node: AtlasNode): boolean {
  const point = layout.value.positions.get(node.skill.id)
  return point !== undefined && overlaps(visibleRect.value, point.x, point.y, point.x + NODE_WIDTH, point.y + NODE_HEIGHT)
}
// The map is one world-sized canvas that moves under the screen with a
// compositor transform, so panning restyles and repaints nothing. Nodes are
// drawn for the screen plus a margin. The drawn area moves when the screen
// comes within half a margin of its edge, so the nodes it adds are still off
// screen: they join the canvas one at a time when the main thread is idle,
// and a pan never waits for them.
/** How far past each edge of the screen the map is drawn, in pixels. */
const DRAWN_MARGIN = 360
/** How many off-screen nodes join the canvas at a time. */
const NODES_PER_FRAME = 1
function drawnAround(at: AtlasCamera): MapRect & { zoom: number; width: number } {
  return { ...rectAround(at, width.value + 2 * DRAWN_MARGIN, height + 2 * DRAWN_MARGIN), zoom: at.zoom, width: width.value }
}
const drawn = ref(drawnAround(camera.value))
function keepDrawn(at: AtlasCamera): void {
  const area = drawn.value, slack = DRAWN_MARGIN / 2, near = rectAround(at, width.value + 2 * slack, height + 2 * slack)
  if (area.zoom === at.zoom && area.width === width.value && near.left >= area.left && near.right <= area.right &&
    near.top >= area.top && near.bottom <= area.bottom) return
  drawn.value = drawnAround(at)
}
watch([camera, width], () => keepDrawn(camera.value))
// Canvas upkeep runs in a task of its own when the main thread is idle, never
// inside a pointer event or a frame, so the frame that shows it does only the
// rendering. (Safari has no idle callbacks, so there it is the next task.)
// Whatever is still scheduled is cancelled when the explorer goes.
const scheduled = new Set<() => void>()
function whenIdle(run: () => void): void {
  let cancel: () => void
  const task = () => { scheduled.delete(cancel); run() }
  if (typeof requestIdleCallback === 'function') {
    const handle = requestIdleCallback(task, { timeout: 100 })
    cancel = () => cancelIdleCallback(handle)
  } else {
    const handle = setTimeout(task, 0)
    cancel = () => clearTimeout(handle)
  }
  scheduled.add(cancel)
}
onBeforeUnmount(() => {
  for (const cancel of scheduled) cancel()
  scheduled.clear()
})
// During a drag the drawn area follows when idle: it moves half a margin
// early, so nothing on screen waits for it.
let followScheduled = false
function followDrag(): void {
  if (followScheduled) return
  followScheduled = true
  whenIdle(() => { followScheduled = false; if (drag?.target) keepDrawn(drag.target) })
}
function placed(node: AtlasNode, rect: MapRect): boolean {
  const point = layout.value.positions.get(node.skill.id)
  return point !== undefined && overlaps(rect, point.x, point.y, point.x + NODE_WIDTH, point.y + NODE_HEIGHT)
}
const drawnNodes = computed(() => props.model.nodes.filter(node => placed(node, drawn.value)))
/**
 * The drawn nodes on the canvas: every one on screen, and the rest one at a
 * time. Ordered by arrival, so a node that joins goes last and the memoised
 * nodes before it keep their places (Vue matches a memoised list by position).
 */
const canvasIds = shallowRef<readonly string[]>(drawnNodes.value.map(node => node.skill.id))
const canvasNodes = computed(() => canvasIds.value.flatMap(id => { const node = nodesById.value.get(id); return node ? [node] : [] }))
// Read through a getter by the node layer, so adding a node re-renders that
// layer and not the whole explorer.
const nodeLayer = { get items(): readonly AtlasNode[] { return web.nodes.value ?? canvasNodes.value } }
let fillScheduled = false
/** Drops nodes that left the drawn area and adds those on screen; with `more`, also a few of the rest. */
function fillCanvas(more: boolean): void {
  const screen = rectAround(drag?.target ?? camera.value, width.value, height)
  const wanted = new Set(drawnNodes.value.map(node => node.skill.id))
  const next = canvasIds.value.filter(id => wanted.has(id)), kept = new Set(next), waiting: string[] = []
  for (const node of drawnNodes.value) {
    if (kept.has(node.skill.id)) continue
    if (placed(node, screen)) next.push(node.skill.id)
    else waiting.push(node.skill.id)
  }
  const added = more ? NODES_PER_FRAME : 0
  if (added > 0) {
    // Nearest the screen first: those are the next to scroll into view.
    const centreX = (screen.left + screen.right) / 2, centreY = (screen.top + screen.bottom) / 2
    const distance = (id: string) => { const point = layout.value.positions.get(id)!; return Math.hypot(point.x + NODE_WIDTH / 2 - centreX, point.y + NODE_HEIGHT / 2 - centreY) }
    waiting.sort((a, b) => distance(a) - distance(b))
    next.push(...waiting.slice(0, added))
  }
  if (next.length !== canvasIds.value.length || next.some((id, index) => id !== canvasIds.value[index])) canvasIds.value = next
  if (waiting.length > added && !fillScheduled) {
    fillScheduled = true
    whenIdle(() => { fillScheduled = false; fillCanvas(true) })
  }
}
watch(drawnNodes, () => fillCanvas(false))
/** The canvas reaches past the world by the most a drawn area can, at the lowest zoom (1). */
const canvasPad = computed(() => ({ x: width.value / 2 + DRAWN_MARGIN, y: height / 2 + DRAWN_MARGIN }))
const canvasBox = computed(() => {
  if (web.canvasBox.value) return web.canvasBox.value
  const pad = canvasPad.value, w = worldBounds.value.x + 2 * pad.x, h = worldBounds.value.y + 2 * pad.y
  return { viewBox: `${-pad.x} ${-pad.y} ${w} ${h}`, width: w * camera.value.zoom, height: h * camera.value.zoom }
})
const canvas = ref<SVGSVGElement>()
/** Moves the canvas so the camera's view fills the screen. Set directly, so no render is involved. */
function placeCanvas(at: AtlasCamera): void {
  // The Simple view moves the canvas itself (useWebGraph).
  if (webMode.value) return
  const screen = rectAround(at, width.value, height), pad = canvasPad.value
  if (canvas.value) canvas.value.style.transform = `translate3d(${-(screen.left + pad.x) * at.zoom}px, ${-(screen.top + pad.y) * at.zoom}px, 0)`
}
watch([camera, width, canvas, () => props.viewMode], () => { if (!drag?.moved) placeCanvas(camera.value) }, { flush: 'post' })
const cameraLabel = computed(() => `${camera.value.x} ${camera.value.y} ${camera.value.zoom}`)
const neighborhoodIds = computed(() => {
  const ids = new Set<string>()
  if (!selected.value || neighborhood.value === 'none') return ids
  ids.add(selected.value.skill.id)
  let frontier = [selected.value]
  for (let step = 0; step < neighborhoodDepth.value; step++) {
    const next: AtlasNode[] = []
    for (const node of frontier) for (const relation of node[neighborhood.value]) {
      if (ids.has(relation.skillId)) continue
      ids.add(relation.skillId)
      const related = nodesById.value.get(relation.skillId)
      if (related) next.push(related)
    }
    frontier = next
  }
  return ids
})
// The map dims everything outside an active focus, so the map always says which one.
const focusSummary = computed(() => {
  if (!selected.value || neighborhood.value === 'none') return ''
  return t(neighborhood.value === 'prerequisites' ? 'skills.atlas.focusShowingPrerequisites' : 'skills.atlas.focusShowingDependents', {
    skill: selected.value.skill.name,
    depth: t(DEPTH_KEYS[neighborhoodDepth.value]),
  })
})
const DEPTH_KEYS = { 1: 'skills.atlas.oneStep', 2: 'skills.atlas.twoSteps', 3: 'skills.atlas.threeSteps' } as const
// A string computed only notifies when the query text changes, so other view
// updates (selection, camera) keep the same match list and its window.
const query = computed(() => rawQuery.value.trim().toLocaleLowerCase())
const searchText = computed(() => new Map(props.model.nodes.map(node => [node.skill.id,
  `${node.skill.name} ${node.skill.description ?? ''} ${node.skill.subject_name ?? ''} ${fieldName(node.fieldId)}`.toLocaleLowerCase()])))
const matches = computed(() => query.value
  ? props.model.nodes.filter(node => searchText.value.get(node.skill.id)?.includes(query.value))
  : props.model.nodes)
/** The match list renders this many rows at first, and this many more on request or on scrolling near its end. */
const LIST_WINDOW = 50
const listLimit = ref(LIST_WINDOW)
watch(matches, () => { listLimit.value = LIST_WINDOW })
const listedMatches = computed(() => matches.value.slice(0, listLimit.value))
const unlisted = computed(() => matches.value.length - listedMatches.value.length)
const list = ref<HTMLUListElement>()
function showMoreMatches(moveFocus: boolean): void {
  const first = listLimit.value
  if (first >= matches.value.length) return
  listLimit.value += LIST_WINDOW
  if (moveFocus) void nextTick(() => list.value?.querySelectorAll<HTMLButtonElement>(':scope > li > button')[first]?.focus())
}
function listScrolled(event: Event): void {
  const target = event.currentTarget
  if (target instanceof HTMLElement && target.scrollTop + target.clientHeight >= target.scrollHeight - 200) showMoreMatches(false)
}
/** The search popup lists this many matches; the full list below holds the rest. */
const SEARCH_RESULTS = 8
/** Past this many matches a search no longer names each one on the Simple graph. */
const SEARCH_NAMED = 40
// Names that start with the query come first, then names that hold it, then
// matches in the description or field.
const searchResults = computed<readonly AtlasSearchResult[]>(() => {
  if (!query.value) return []
  const place = (node: AtlasNode) => { const at = node.skill.name.toLocaleLowerCase().indexOf(query.value); return at === 0 ? 0 : at > 0 ? 1 : 2 }
  return [...matches.value].sort((a, b) => place(a) - place(b)).slice(0, SEARCH_RESULTS).map(node => ({ id: node.skill.id, name: node.skill.name,
    detail: `${fieldName(node.fieldId)} · ${present.state(node)}`, color: color(node.fieldId) }))
})
const search = ref<InstanceType<typeof AtlasSearch>>()
/** A match chosen from the search: selected, brought to the middle of the map, and given keyboard focus, with the search cleared. */
function chooseMatch(skillId: string): void {
  update({ query: '' })
  void nextTick(() => {
    select(skillId, true)
    void nextTick(() => focusNode(skillId))
  })
}
/** Lights the match the search popup rests on, so the learner sees where it is before choosing. */
function previewMatch(skillId: string | null): void { web.hover(skillId) }
function focusNode(skillId: string): void {
  if (web.focusDot(skillId)) return
  nodeElements().find(item => item.dataset.skill === skillId)?.querySelector<HTMLElement>('.map-node')?.focus({ preventScroll: true })
}
const section = ref<HTMLElement>()
const mapElement = ref<HTMLElement>()
// The Simple graph takes the height its scroll area has left, so the whole graph
// and its legend fill the window or the dialog and nothing is wasted below.
/** The least height of the Simple graph, and the room kept under it for its legend, in pixels. */
const WEB_MIN_HEIGHT = 380, WEB_BELOW = 64
const webHeight = ref<number | null>(null)
function scrollParent(element: HTMLElement): HTMLElement | null {
  for (let at = element.parentElement; at; at = at.parentElement) {
    const overflow = getComputedStyle(at).overflowY
    if (overflow === 'auto' || overflow === 'scroll') return at
  }
  return null
}
function fitWebHeight(): void {
  const map = mapElement.value
  // Filling its owner, the graph takes whatever height its pane has.
  if (props.fill || !webMode.value || !map || typeof map.getBoundingClientRect !== 'function') { webHeight.value = null; return }
  const scroller = scrollParent(map), box = map.getBoundingClientRect()
  // Where the graph starts in its scroll area, wherever that is scrolled to.
  const top = scroller ? box.top - scroller.getBoundingClientRect().top + scroller.scrollTop : box.top + window.scrollY
  const room = (scroller ? scroller.clientHeight : window.innerHeight) - top - WEB_BELOW
  // Unmeasured (hidden, or in a test without layout): the stylesheet's own height stands.
  webHeight.value = box.width > 0 && room > 0 ? Math.max(WEB_MIN_HEIGHT, Math.round(room)) : null
}
let heightObserver: ResizeObserver | undefined
onMounted(() => {
  window.addEventListener('resize', fitWebHeight)
  if (typeof ResizeObserver !== 'undefined' && section.value) {
    heightObserver = new ResizeObserver(fitWebHeight)
    heightObserver.observe(section.value)
    const scroller = scrollParent(section.value)
    if (scroller) heightObserver.observe(scroller)
  }
  void nextTick(fitWebHeight)
})
onBeforeUnmount(() => { window.removeEventListener('resize', fitWebHeight); heightObserver?.disconnect() })
watch([() => props.viewMode, mapElement], () => void nextTick(fitWebHeight), { flush: 'post' })
const inspector = ref<HTMLElement>()
/**
 * How far the inspector reaches over the map, in pixels: from its end edge
 * (floating beside a wide graph) or from its bottom (the sheet on a phone).
 * A selected dot is kept clear of it.
 */
function inspectorCover(): { end: number; bottom: number } {
  const map = mapElement.value?.getBoundingClientRect(), panel = inspector.value?.getBoundingClientRect()
  if (!map || !panel || !panel.width || !panel.height || panel.top >= map.bottom || panel.bottom <= map.top || panel.left >= map.right || panel.right <= map.left) return { end: 0, bottom: 0 }
  // A panel as wide as the map covers it from below; a narrower one from the side.
  if (panel.width >= map.width - 16) return { end: 0, bottom: Math.max(0, map.bottom - panel.top) }
  const rtl = getComputedStyle(mapElement.value!).direction === 'rtl'
  return { end: Math.max(0, rtl ? panel.right - map.left : map.right - panel.left), bottom: 0 }
}
// The app's "focus search" key (slash unless the learner rebound it) goes to
// this graph's search while focus is inside the graph, or anywhere in the
// dialog that holds it, and to the app-wide search everywhere else.
const { registerAction, shortcuts, formatCombo } = useKeyboardShortcuts()
const searchKey = computed(() => { const keys = shortcuts['focus-search']?.keys; return keys ? formatCombo(keys) : '/' })
function searchInReach(): boolean {
  if (!search.value || !section.value) return false
  const at = document.activeElement
  return at !== null && at !== document.body && (section.value.closest('[role="dialog"]') ?? section.value).contains(at)
}
registerAction('focus-search', () => search.value?.focus(), { when: searchInReach })
const bloomMatches = computed(() => matches.value.filter(bloomMatch))
function bloomMatch(node: AtlasNode): boolean { return detailedMode.value && bloomEmphasis.value !== null && node.earnedBloom?.rank === bloomEmphasis.value }
const matchIds = computed(() => new Set(matches.value.map(node => node.skill.id)))
/** The Simple view's names, above the canvas; the pan moves it with the canvas. */
const webNames = ref<HTMLElement>()
// Simple: the same node elements placed by the web graph's geometry and
// wearing its dot skin. The adapter holds every Simple-only branch and the
// camera a gesture moves; each handler below delegates to it once.
const web = useExplorerWeb({
  input: () => ({ model: props.model, view: props.view, viewMode: props.viewMode, reducedMotion: props.reducedMotion === true,
    webPositions: props.webPositions, neighborhoodIds: neighborhoodIds.value, matchIds: matchIds.value, searching: query.value !== '',
    nameMatches: query.value !== '' && matches.value.length <= SEARCH_NAMED }),
  update, dragged: positions => emit('web-drag', positions), reset: () => emit('web-reset'), open: skillId => emit('open-skill', skillId), whenIdle, map: mapElement,
  layers: () => [canvas.value, webNames.value],
})
function setDepth(event: Event): void {
  const value = event.target instanceof HTMLSelectElement ? Number(event.target.value) : null
  if (!isAtlasDepth(value)) return
  update({ neighborhoodDepth: value, ...web.depthPatch() })
}
function fieldName(fieldId: string | null): string {
  return present.fieldName(props.model.fieldById.get(fieldId) ?? { id: fieldId, name: null })
}
// Region headings are translated once per model and language, not on every render.
const regionHeadings = computed(() => {
  void locale.value
  return new Map(layout.value.regions.map(region => [region, { name: fieldName(region.field.id), counts: t('skills.atlas.fieldCounts', { ...region.field }) }]))
})
const status = present.evidence
// Map labels are translated once per node and language: a pan, or a redraw
// of the nodes, only looks them up.
const nodeTexts = computed(() => {
  void locale.value
  void props.model
  return new WeakMap<AtlasNode, { name: string; evidence: string }>()
})
function nodeText(node: AtlasNode): { name: string; evidence: string } {
  let text = nodeTexts.value.get(node)
  if (!text) { text = { name: present.accessibleName(node), evidence: status(node) }; nodeTexts.value.set(node, text) }
  return text
}
const bloomOptions = computed(() => {
  void locale.value
  return BLOOM_ORDER.map((level, rank) => ({ rank, label: present.bloomLabel(level) }))
})
/** An inspector relation's state, from its node when loaded: earned, Ready next or Ready. */
function relationNode(relation: { skillId: string; earned?: boolean }): Pick<AtlasNode, 'status' | 'readyNext'> {
  return nodesById.value.get(relation.skillId) ?? { status: relation.earned ? 'earned' : 'ready', readyNext: false }
}
function relationLabel(relation: { skillId: string; name: string; earned?: boolean }): string {
  const node = relationNode(relation)
  const key = node.status === 'earned' ? 'skills.atlas.inspectEarned' : node.readyNext ? 'skills.atlas.inspectReadyNext' : 'skills.atlas.inspectReady'
  return t(key, { name: relation.name })
}
const RELATION_TYPE_KEYS = {
  related: 'skills.atlas.relationRelated',
  complementary: 'skills.atlas.relationComplementary',
  alternative: 'skills.atlas.relationAlternative',
} as const satisfies Record<SkillRelationType, string>
function relationTypeText(type: SkillRelationType): string { return t(RELATION_TYPE_KEYS[type]) }
function color(fieldId: string | null): string { return atlasFieldColor(props.model.fieldById.get(fieldId) ?? { id: fieldId, slot: null }) }
function update(patch: Partial<AtlasViewState>): void {
  emit('update:view', { ...props.view, ...web.withPendingCamera(patch) })
}
function preserveOverviewFocus(): void {
  if (!viewport.value?.querySelector('.atlas-overview')?.contains(document.activeElement)) return
  void nextTick(() => {
    if (document.activeElement === document.body) viewport.value?.querySelector<SVGSVGElement>('.atlas-map')?.focus({ preventScroll: true })
  })
}
/** Selects a skill. `fromElsewhere` marks a choice made off the map (the list, a relation), which Simple brings into view. */
function select(skillId: string, fromElsewhere = false): void {
  const node = nodesById.value.get(skillId)
  const point = layout.value.positions.get(skillId)
  if (!node || !point) return
  if (web.select(skillId, fromElsewhere)) return
  update({ selectedSkillId: skillId, focusedFieldId: node.fieldId, unassignedFocused: node.fieldId === null,
    inspectorCollapsed: false, camera: { x: point.x + NODE_WIDTH / 2, y: point.y + NODE_HEIGHT / 2, zoom: camera.value.zoom } })
  preserveOverviewFocus()
}
const inspectorHeading = ref<HTMLElement>()
/** A relation chosen in the inspector: the inspector shows the new skill, and focus moves to its name instead of being lost with the row. */
function selectRelated(skillId: string): void {
  select(skillId, true)
  void nextTick(() => inspectorHeading.value?.focus({ preventScroll: true }))
}
function focus(field: AtlasField): void {
  if (web.focusField(field)) return
  const region = layout.value.regions.find(item => item.field.id === field.id)
  if (!region) return
  update({ focusedFieldId: field.id, unassignedFocused: field.id === null,
    camera: regionCamera(region, width.value) })
  preserveOverviewFocus()
}
function dimmed(node: AtlasNode): boolean {
  // Simple fades through its dot skin.
  if (webMode.value) return false
  if (node.skill.id === selectedId.value) return false
  return (rawQuery.value !== '' && !matchIds.value.has(node.skill.id)) ||
    (bloomEmphasis.value !== null && node.earnedBloom?.rank !== bloomEmphasis.value) ||
    (neighborhoodIds.value.size > 0 && !neighborhoodIds.value.has(node.skill.id))
}
function clampZoom(value: number): number { return Math.min(1.8, Math.max(1, value)) }
/** Zooms the Detailed map by a factor, keeping the map point under a pointer (the middle by default) where it is. */
function zoomDetailed(factor: number, event?: MouseEvent): void {
  const at = camera.value, zoom = clampZoom(at.zoom * factor)
  if (zoom === at.zoom) return
  const rect = event && mapElement.value?.getBoundingClientRect()
  const x = event && rect ? event.clientX - rect.left - rect.width / 2 : 0, y = event && rect ? event.clientY - rect.top - rect.height / 2 : 0
  update({ camera: movedCamera({ x: at.x + x / at.zoom, y: at.y + y / at.zoom, zoom }, -x, -y) })
}
/** Zoom per pixel of wheel travel, as on the Simple graph; a trackpad pinch (a wheel with Ctrl held) has small deltas and zooms faster. */
const WHEEL_RATE = 0.002, PINCH_RATE = 10
/** The wheel zooms the map about the pointer. */
function wheel(event: WheelEvent): void {
  if (web.wheel(event)) return
  event.preventDefault()
  const pixels = event.deltaY * (event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? height : 1)
  zoomDetailed(Math.exp(-pixels * WHEEL_RATE * (event.ctrlKey ? PINCH_RATE : 1)), event)
}
/** A double click opens the skill under it; on a map's background it zooms in about the pointer. */
function doubleClick(event: MouseEvent): void {
  if (web.doubleClick(event)) return
  const skillId = event.target instanceof Element ? event.target.closest('.map-node-box[data-skill]')?.getAttribute('data-skill') : null
  if (skillId) emit('open-skill', skillId)
  else zoomDetailed(1.3, event)
}
const worldBounds = computed(() => ({
  x: Math.max(REGION_WIDTH, ...layout.value.regions.map(region => region.x + region.width)),
  y: Math.max(MAP_HEIGHT, ...layout.value.regions.map(region => region.y + region.height)),
}))
function movedCamera(origin: AtlasCamera, x: number, y: number): AtlasCamera {
  return { ...origin,
    x: Math.max(0, Math.min(worldBounds.value.x, origin.x + x / origin.zoom)),
    y: Math.max(0, Math.min(worldBounds.value.y, origin.y + y / origin.zoom)) }
}
function pan(x: number, y: number): void { update({ camera: movedCamera(camera.value, x, y) }) }
// A drag moves only the canvas, so the shared view (and everything derived
// from it, such as the match list) stays put until the drag ends.
let drag: { id: number; x: number; y: number; camera: AtlasCamera; moved: boolean; target: AtlasCamera | null } | null = null
let suppressMapClick = false
/** Shows the grabbing cursor over the map without restyling what is drawn on it. */
const grabCover = ref<HTMLElement>()
function stopDrag(): void {
  const wasMoving = drag?.moved === true
  drag = null
  if (grabCover.value) grabCover.value.hidden = true
  if (wasMoving) void nextTick(() => placeCanvas(camera.value))
}
// Touch events supply both active contacts together. Keep the point beneath
// their initial midpoint anchored as the fingers spread or move together.
let pinch: { distance: number; zoom: number; anchor: WebPoint } | null = null
function detailedPinch(event: TouchEvent): void {
  if (!detailedMode.value) return
  if (event.touches.length !== 2) {
    pinch = null
    return
  }
  const map = event.currentTarget as HTMLElement
  const contacts = Array.from(event.touches).filter(touch => touch.target instanceof Node && map.contains(touch.target))
  const [first, second] = contacts
  if (!first || !second) {
    pinch = null
    return
  }
  const rect = map.getBoundingClientRect()
  const x = (first.clientX + second.clientX) / 2 - rect.left - rect.width / 2
  const y = (first.clientY + second.clientY) / 2 - rect.top - rect.height / 2
  const distance = Math.max(1, Math.hypot(first.clientX - second.clientX, first.clientY - second.clientY))
  if (!pinch) {
    const at = drag?.target ?? camera.value
    stopDrag()
    suppressMapClick = true
    pinch = { distance, zoom: at.zoom, anchor: { x: at.x + x / at.zoom, y: at.y + y / at.zoom } }
    if (at !== camera.value) update({ camera: at })
    return
  }
  const zoom = clampZoom(pinch.zoom * distance / pinch.distance)
  update({ camera: movedCamera({ ...pinch.anchor, zoom }, -x, -y) })
}
function pointerDown(event: PointerEvent): void {
  if (web.pointerDown(event)) return
  if (event.isPrimary === false) return
  if (event.button !== 0) return
  suppressMapClick = false
  drag = { id: event.pointerId, x: event.clientX, y: event.clientY, camera: { ...camera.value }, moved: false, target: null }
}
function pointerMove(event: PointerEvent): void {
  if (web.pointerMove(event)) return
  if (!drag || event.pointerId !== drag.id) return
  const dx = event.clientX - drag.x, dy = event.clientY - drag.y
  if (!drag.moved && Math.hypot(dx, dy) < 6) return
  if (!drag.moved) {
    drag.moved = true
    suppressMapClick = true
    if (grabCover.value) grabCover.value.hidden = false
    ;(event.currentTarget as HTMLElement).setPointerCapture?.(event.pointerId)
  }
  drag.target = movedCamera(drag.camera, -dx, -dy)
  placeCanvas(drag.target)
  followDrag()
}
function pointerEnd(event: PointerEvent): void {
  // Moving implicit capture from a touched card to the map also fires a
  // bubbling lostpointercapture on the card. The map still owns that drag.
  if (event.type === 'lostpointercapture' && event.target !== event.currentTarget) return
  if (web.pointerEnd(event)) return
  if (drag?.id !== event.pointerId) return
  const moved = drag.target
  stopDrag()
  const map = event.currentTarget as HTMLElement
  if (map.hasPointerCapture?.(event.pointerId)) map.releasePointerCapture(event.pointerId)
  if (moved) update({ camera: moved })
}
function mapClick(event: MouseEvent): void {
  if (web.click(event)) return
  if (suppressMapClick && event.detail !== 0) { event.stopPropagation(); event.preventDefault() }
}
function keyPan(event: KeyboardEvent): void {
  if (web.keyDown(event)) return
  if (event.ctrlKey || event.metaKey || event.altKey) return
  // Enter on the selected skill opens it, as a double click does; on any other it selects, as usual.
  if (event.key === 'Enter' && event.target instanceof HTMLElement && event.target.matches('.map-node.is-selected') && selectedId.value) {
    event.preventDefault()
    emit('open-skill', selectedId.value)
    return
  }
  if (event.key === '+' || event.key === '=') { event.preventDefault(); zoomDetailed(1.2); return }
  if (event.key === '-' || event.key === '_') { event.preventDefault(); zoomDetailed(1 / 1.2); return }
  if (event.target !== event.currentTarget) return
  const moves: Record<string, [number, number]> = { ArrowLeft: [-PAN_STEP, 0], ArrowRight: [PAN_STEP, 0], ArrowUp: [0, -PAN_STEP], ArrowDown: [0, PAN_STEP] }
  const move = moves[event.key]
  if (move) { event.preventDefault(); pan(...move) }
}
function escapeFocus(event: KeyboardEvent): void {
  if (event.key !== 'Escape' || neighborhood.value === 'none') return
  event.stopPropagation()
  update({ neighborhood: 'none' })
}
/**
 * Clears selection, focus, narrowing, search and cameras. The display toggles
 * are preferences, like the view, and stay. In Simple it also puts every
 * dragged dot back, and the cleared camera fits the graph.
 */
function reset(): void {
  const { webNames, webArrows, webRelated } = props.view
  update({ ...createAtlasViewState(), webNames, webArrows, webRelated })
  web.reset()
}
/**
 * Set when the learner switches here, until the view arrives. A change made
 * elsewhere (the other surface, or the remembered view loading after mount)
 * applies at once without travel or an announcement.
 */
let switchRequested = false
function chooseView(mode: SkillGraphView): void {
  if (mode === props.viewMode) return
  switchRequested = true
  emit('update:viewMode', mode)
}
// The learner's own switch is announced. In full motion the nodes travel from
// their old places and sizes to their new ones while the old edges fade out;
// the new edges, hidden meanwhile, then fade back in.
const viewAnnouncement = ref('')
const switching = ref(false)
let switchTimer: ReturnType<typeof setTimeout> | undefined
/** A still copy of the edges as drawn before the switch, fading out while the nodes travel. */
let leavingEdges: SVGSVGElement | undefined
function finishSwitch(): void {
  if (switchTimer !== undefined) clearTimeout(switchTimer)
  switchTimer = undefined
  switching.value = false
  leavingEdges?.remove()
  leavingEdges = undefined
}
onBeforeUnmount(finishSwitch)
function nodeElements(): SVGForeignObjectElement[] {
  return [...canvas.value?.querySelectorAll<SVGForeignObjectElement>('foreignObject[data-skill]') ?? []]
}
/**
 * Copies the canvas as it stands, edges only, over the map and fades it out.
 * The copy keeps the old view box, size and placement, so the old curves stay
 * where they were while the canvas beneath re-renders for the new view.
 */
function holdLeavingEdges(): void {
  const source = canvas.value, edges = source?.querySelector('.map-edges'), map = source?.parentElement
  if (!source || !edges || !map) return
  const copy = source.cloneNode(false) as SVGSVGElement
  copy.classList.add('atlas-canvas-leaving')
  copy.setAttribute('aria-hidden', 'true')
  copy.appendChild(edges.cloneNode(true))
  map.appendChild(copy)
  leavingEdges = copy
  animateMotion(copy, [{ opacity: 1 }, { opacity: 0 }], 'slow')
}
/** Moves and resizes each node that was on the canvas before the switch from its old box to its new one. */
function travel(before: Map<string, DOMRect>): void {
  for (const element of nodeElements()) {
    const from = before.get(element.dataset.skill ?? ''), to = element.getBoundingClientRect()
    if (!from || !to.width || !to.height) continue
    // Canvas units per screen pixel differ by view (Detailed zooms).
    const scale = to.width / (Number(element.getAttribute('width')) || to.width)
    const dx = (from.left + from.width / 2 - to.left - to.width / 2) / scale
    const dy = (from.top + from.height / 2 - to.top - to.height / 2) / scale
    // Scaled about the box's centre (see .map-node-box), so the centre travels by dx, dy.
    const sx = from.width / to.width, sy = from.height / to.height
    if (dx || dy || sx !== 1 || sy !== 1) animateMotion(element, [{ transform: `translate(${dx}px, ${dy}px) scale(${sx}, ${sy})` }, { transform: 'none' }], 'slow')
  }
}
/** One whole sentence per view, announced when the learner switches to it. */
const VIEW_ANNOUNCEMENTS = {
  simple: 'skills.atlas.viewChangedSimple',
  detailed: 'skills.atlas.viewChangedDetailed',
} as const satisfies Record<SkillGraphView, string>
watch(() => props.viewMode, mode => {
  pinch = null
  stopDrag()
  finishSwitch()
  const requested = switchRequested
  switchRequested = false
  if (!requested) return
  viewAnnouncement.value = t(VIEW_ANNOUNCEMENTS[mode])
  if (motionReduced.value) return
  // Read before the re-render (a pre-flush watcher), so the old places are known.
  const before = new Map(nodeElements().map(element => [element.dataset.skill ?? '', element.getBoundingClientRect()]))
  holdLeavingEdges()
  switching.value = true
  switchTimer = setTimeout(finishSwitch, motionDuration('slow'))
  void nextTick(() => travel(before))
})
// Edge geometry depends only on the layout, so it is built once per model.
const edgeShapes = computed(() => props.model.edges.flatMap((edge): EdgeShape[] => {
  const from = layout.value.positions.get(edge.prerequisite_id)
  const to = layout.value.positions.get(edge.skill_id)
  if (!from || !to) return [] // Unloaded endpoints remain explicit in the inspector.
  const x1 = from.x + NODE_WIDTH, y1 = from.y + NODE_HEIGHT / 2
  const x2 = to.x, y2 = to.y + NODE_HEIGHT / 2
  const bend = Math.max(42, Math.min(160, Math.abs(x2 - x1) / 2))
  // A cubic Bezier stays inside the box of its control points.
  return [{ edge, path: `M ${x1} ${y1} C ${x1 + bend} ${y1}, ${x2 - bend} ${y2}, ${x2} ${y2}`, x2, y2 }]
}))
/** Every Detailed curve ends heading right, so its arrowhead is a fixed triangle at its end. */
function detailedArrowHead({ x2, y2 }: EdgeShape, length: number): string {
  return `M ${x2} ${y2} l ${-length} ${-length / 2} l 0 ${length} z`
}
// All edges are a few paths (lines and arrowheads per emphasis), drawn whole
// and rebuilt only when the model or the focus changes. A pan or a redraw of
// the nodes never touches them, and they add a few elements, not thousands.
function edgeActive(edge: AtlasModel['edges'][number]): boolean {
  return neighborhoodIds.value.size > 0
    ? neighborhoodIds.value.has(edge.prerequisite_id) && neighborhoodIds.value.has(edge.skill_id)
    : edge.prerequisite_id === selectedId.value || edge.skill_id === selectedId.value
}
const edgePaths = computed(() => sortEdgePaths(edgeShapes.value, edgeActive, detailedArrowHead))
// Overview summaries are built once per model, in one pass over its edges.
const fieldConnections = computed(() => {
  const connected = new Map<string | null, Set<string | null>>()
  const link = (field: string | null, other: string | null) => {
    const set = connected.get(field) ?? new Set<string | null>()
    set.add(other)
    connected.set(field, set)
  }
  for (const edge of props.model.edges) {
    const from = nodesById.value.get(edge.prerequisite_id), to = nodesById.value.get(edge.skill_id)
    if (!from || !to || from.fieldId === to.fieldId) continue
    link(from.fieldId, to.fieldId)
    link(to.fieldId, from.fieldId)
  }
  return new Map(props.model.fields.map(field => [field.id, props.model.fields.filter(item => connected.get(field.id)?.has(item.id))]))
})
function connections(field: AtlasField): readonly AtlasField[] { return fieldConnections.value.get(field.id) ?? [] }
const earnedByField = computed(() => new Map(props.model.fields.map(field => [field.id,
  field.nodeIds.flatMap(nodeId => { const node = nodesById.value.get(nodeId); return node?.status === 'earned' ? [node] : [] })])))
const earnedPreviews = computed(() => new Map([...earnedByField.value].map(([fieldId, nodes]) => [fieldId,
  [...nodes].sort((a, b) => Number(bloomMatch(b)) - Number(bloomMatch(a))).slice(0, 2)])))
function earnedPreview(field: AtlasField): readonly AtlasNode[] { return earnedPreviews.value.get(field.id) ?? [] }
function setBloom(event: Event): void {
  const value = event.target instanceof HTMLSelectElement ? event.target.value : ''
  const rank = value === '' ? null : Number(value)
  update({ bloomEmphasis: isBloomRank(rank) ? rank : null })
}
</script>

<template>
  <section ref="section" class="atlas" :class="{ 'motion-reduced': motionReduced, 'is-web': webMode, 'is-fill': fill }" :style="webHeight ? { '--web-map-height': `${webHeight}px` } : undefined" :aria-label="t('skills.atlas.title')" @keydown="escapeFocus">
    <header class="atlas-heading">
      <div><h2>{{ t('skills.atlas.fieldCounts', model.counts) }}</h2></div>
      <div class="atlas-heading-actions">
        <div v-roving-toolbar class="atlas-view-switch" :aria-label="t('skills.atlas.viewGroup')">
          <button type="button" :aria-pressed="viewMode === 'simple'" @click="chooseView('simple')"><svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true"><circle cx="3" cy="4" r="1.6" /><circle cx="12.5" cy="3" r="1.6" /><circle cx="8" cy="8.5" r="1.9" /><circle cx="3.5" cy="13" r="1.6" /><circle cx="13" cy="12.5" r="1.6" /><path d="M4.3 5l2.4 2.3M11.3 4l-2.2 3.2M6.7 9.8l-2 2M9.5 9.5l2.3 2" /></svg>{{ t('skills.atlas.viewSimple') }}</button>
          <button type="button" :aria-pressed="viewMode === 'detailed'" @click="chooseView('detailed')"><svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.5" aria-hidden="true"><rect x="1.5" y="2" width="6" height="5" rx="1.2" /><rect x="8.5" y="2" width="6" height="5" rx="1.2" /><rect x="1.5" y="9" width="6" height="5" rx="1.2" /><rect x="8.5" y="9" width="6" height="5" rx="1.2" /></svg>{{ t('skills.atlas.viewDetailed') }}</button>
        </div>
        <button class="atlas-reset" type="button" :aria-label="t('skills.atlas.reset')" :title="t('skills.atlas.reset')" @click="reset">
          <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><path d="M4 10a8 8 0 1 1 1 7M4 4v6h6" /></svg>
          <span>{{ t('skills.atlas.reset') }}</span>
        </button>
      </div>
    </header>
    <div class="atlas-toolbar" :class="{ 'is-web': webMode, 'display-open': displayOpen }">
      <AtlasSearch ref="search" :model-value="view.query" :results="searchResults" :total="matches.length" :label="t('skills.atlas.search')" :label-hidden="webMode" :shortcut="searchKey"
        :empty-text="t('skills.atlas.noResults')" :more-text="count => t('skills.atlas.searchMore', { count })" @update:model-value="update({ query: $event })" @choose="chooseMatch" @preview="previewMatch" />
      <button v-if="view.query" type="button" @click="update({ query: '' })">{{ t('skills.atlas.clearSearch') }}</button>
      <button class="display-toggle" type="button" :aria-expanded="displayOpen" :aria-controls="`${id}-display`" @click="displayOpen = !displayOpen">
        {{ t('skills.atlas.webDisplay') }} <span aria-hidden="true">{{ displayOpen ? '▴' : '▾' }}</span>
      </button>
      <div :id="`${id}-display`" class="display-options">
        <label v-if="detailedMode"><span>{{ t('skills.atlas.bloomLegend') }}</span><select :value="view.bloomEmphasis ?? ''" @change="setBloom"><option value="">{{ t('skills.atlas.allBloom') }}</option><option v-for="option in bloomOptions" :key="option.rank" :value="option.rank">{{ option.label }}</option></select></label>
        <!-- Simple: what the graph shows, and how. -->
        <div v-if="webMode" v-roving-toolbar class="web-tools" :aria-label="t('skills.atlas.webDisplay')">
          <div class="web-tool-group is-segmented" data-roving-group role="group" :aria-label="t('skills.atlas.webShow')">
            <button type="button" :aria-pressed="!web.narrowed.value" @click="web.narrow(false)">{{ t('skills.atlas.webWhole') }}</button>
            <button type="button" :aria-pressed="web.narrowed.value" :disabled="!selected" @click="web.narrow(true)">{{ t('skills.atlas.webAround') }}</button>
          </div>
          <label v-if="web.narrowed.value" class="web-depth"><span class="sr-only">{{ t('skills.atlas.depth') }}</span><select :value="view.neighborhoodDepth" @change="setDepth"><option v-for="depth in ATLAS_DEPTHS" :key="depth" :value="depth">{{ t(DEPTH_KEYS[depth]) }}</option></select></label>
          <div class="web-tool-group" data-roving-group role="group" :aria-label="t('skills.atlas.webDisplay')">
            <button type="button" :aria-pressed="view.webNames" @click="update({ webNames: !view.webNames })">{{ t('skills.atlas.webNames') }}</button>
            <button type="button" :aria-pressed="view.webArrows" @click="update({ webArrows: !view.webArrows })">{{ t('skills.atlas.webArrows') }}</button>
            <button type="button" :aria-pressed="view.webRelated" @click="update({ webRelated: !view.webRelated })">{{ t('skills.atlas.webRelated') }}</button>
          </div>
        </div>
      </div>
    </div>
    <p v-if="detailedMode" class="atlas-legend" :class="{ 'display-open': displayOpen }">{{ t('skills.atlas.legend') }}</p>
    <p role="status" class="atlas-feedback" :class="{ 'has-feedback': highlightedIds.length }" aria-live="polite"><template v-if="highlightedIds.length">{{ t('skills.atlas.updated') }}: {{ highlightedIds.slice(0, 3).map(skillId => nodesById.get(skillId)?.skill.name).filter(Boolean).join(', ') }}{{ highlightedIds.length > 3 ? '…' : '' }}</template><span v-else-if="viewAnnouncement" class="sr-only">{{ viewAnnouncement }}</span></p>
    <nav v-roving-toolbar role="navigation" class="atlas-fields" :class="{ 'is-web': webMode }" :aria-label="t('skills.atlas.overview')">
      <button v-if="webMode" type="button" :aria-pressed="!fieldFocused" @click="web.allFields()">{{ t('skills.atlas.webAllFields') }}</button>
      <button v-else type="button" :aria-pressed="overview" @click="update({ focusedFieldId: null, unassignedFocused: false, camera: null, neighborhood: 'none' })">{{ t('skills.atlas.overview') }}</button>
      <button v-for="field in model.fields" :key="field.id === null ? 'unassigned' : `field:${field.id}`" type="button" :style="{ '--field': color(field.id) }" :aria-pressed="fieldFocused && field.id === view.focusedFieldId" @click="focus(field)"><i class="field-dot" aria-hidden="true" />{{ fieldName(field.id) }} <small v-if="webMode" :title="t('skills.atlas.fieldEarned', { earned: field.earned, total: field.total })"><span aria-hidden="true">{{ field.earned }}/{{ field.total }}</span><span class="sr-only">{{ t('skills.atlas.fieldEarned', { earned: field.earned, total: field.total }) }}</span></small><small v-else>{{ t('skills.atlas.fieldEarned', { earned: field.earned, total: field.total }) }}</small></button>
    </nav>
    <div class="atlas-workspace">
      <div class="atlas-main">
        <p v-if="detailedMode && view.bloomEmphasis !== null" class="bloom-summary" role="status">{{ t('skills.atlas.bloomSummary', { level: present.bloomLabel(BLOOM_ORDER[view.bloomEmphasis]), count: bloomMatches.length }) }}</p>
        <div ref="viewport" class="atlas-viewport">
          <div ref="widthProbe" class="atlas-width-probe" aria-hidden="true" />
          <div v-if="overview && detailedMode" class="atlas-overview">
            <p class="atlas-overview-hint">{{ t('skills.atlas.overviewHint') }}</p>
            <article v-for="region in layout.regions" :key="region.field.id === null ? 'unassigned' : `field:${region.field.id}`" class="field-card" :style="{ '--field': color(region.field.id) }">
              <button class="field-title" type="button" :aria-label="t('skills.atlas.focusField', { field: fieldName(region.field.id) })" @click="focus(region.field)"><span>{{ fieldName(region.field.id) }}</span><span aria-hidden="true">↗</span></button>
              <p>{{ t('skills.atlas.fieldCounts', { ...region.field }) }}</p>
              <div class="field-progress" aria-hidden="true"><span :style="{ width: `${region.field.earned / region.field.total * 100}%` }" /></div>
              <button v-for="node in earnedPreview(region.field)" :key="node.skill.id" class="field-earned" :class="{ 'is-bloom-match': bloomMatch(node) }" type="button" :aria-label="present.accessibleName(node)" @click="select(node.skill.id)"><span class="skill-name" dir="auto">{{ node.skill.name }}</span><span><span aria-hidden="true">✓ </span>{{ status(node) }}</span></button>
              <p v-if="region.field.earned > 2" class="atlas-muted">{{ t('skills.atlas.moreEarned', { count: region.field.earned - 2 }) }}</p>
              <div v-if="connections(region.field).length" class="field-connections"><span>{{ t('skills.atlas.fieldConnections') }}</span><button v-for="other in connections(region.field)" :key="other.id === null ? 'unassigned' : `field:${other.id}`" type="button" @click="focus(other)">{{ fieldName(other.id) }} <span aria-hidden="true">↗</span></button></div>
            </article>
            <p v-if="!model.nodes.length">{{ t('skills.atlas.empty') }}</p>
          </div>
          <template v-else>
            <div class="map-focus" :class="{ 'is-active': focusSummary }">
              <p role="status">{{ focusSummary }}</p>
              <button v-if="focusSummary" type="button" @click="update({ neighborhood: 'none' })">{{ t('skills.atlas.clearFocus') }}</button>
            </div>
            <!-- One canvas and one element per node in both views: a switch re-skins and moves them. -->
            <div class="atlas-stage">
            <div ref="mapElement" class="atlas-map" :class="{ 'is-web': webMode, 'is-switching': switching }" :style="{ height: webMode ? undefined : `${height}px` }" :data-camera="detailedMode ? cameraLabel : undefined" :tabindex="detailedMode ? 0 : undefined" role="group" :aria-label="t('skills.atlas.map')" :aria-describedby="`${id}-map-help`" @keydown="keyPan" @keyup="web.keyUp" @focusin="web.focusIn" @focusout="web.focusOut" @wheel="wheel" @dblclick="doubleClick" @touchstart.passive="detailedPinch" @touchmove.passive="detailedPinch" @touchend.passive="detailedPinch" @touchcancel.passive="detailedPinch" @pointerdown="pointerDown" @pointermove="pointerMove" @pointerup="pointerEnd" @pointercancel="pointerEnd" @lostpointercapture="pointerEnd" @pointerleave="web.pointerLeave" @click.capture="mapClick">
              <svg ref="canvas" class="atlas-canvas" :viewBox="canvasBox.viewBox" :width="canvasBox.width" :height="canvasBox.height">
                <template v-if="detailedMode">
                  <g v-for="region in layout.regions" :key="region.field.id === null ? 'unassigned' : `field:${region.field.id}`" :style="{ '--field': color(region.field.id) }">
                    <rect :x="region.x" :y="region.y" :width="region.width" :height="region.height" rx="24" class="map-region" />
                    <foreignObject :x="region.x + REGION_HEADING_BOX.dx" :y="region.y + REGION_HEADING_BOX.dy" :width="REGION_HEADING_BOX.width" :height="REGION_HEADING_BOX.height"><div class="region-heading"><strong>{{ regionHeadings.get(region)?.name }}</strong><span>{{ regionHeadings.get(region)?.counts }}</span></div></foreignObject>
                  </g>
                </template>
                <g class="map-edges" aria-hidden="true">
                  <AtlasNodeLayer v-if="webMode" v-slot="{ items }" :source="web.lineLayer"><WebGraphLines v-for="lines in items" :key="0" :lines="lines" /></AtlasNodeLayer>
                  <AtlasNodeLayer v-if="webMode" v-slot="{ items }" :source="web.dotLayer"><WebGraphDots v-for="drawn in items" :key="0" :layers="drawn.layers" :selected="drawn.selected" /></AtlasNodeLayer>
                  <template v-else>
                    <path class="map-edge" :d="edgePaths.plain.path" /><path class="map-edge-head" :d="edgePaths.plain.heads" />
                    <path class="map-edge map-edge-active" :d="edgePaths.active.path" /><path class="map-edge-head map-edge-active" :d="edgePaths.active.heads" />
                  </template>
                </g>
                <AtlasNodeLayer v-slot="{ items }" :source="nodeLayer">
                  <foreignObject v-for="node in items" :key="node.skill.id" v-memo="[node, nodeBoxes, viewMode, web.dot(node), locale, onScreen(node), node.skill.id === view.selectedSkillId, node.readyNext, bloomMatch(node), dimmed(node), highlightedIds.includes(node.skill.id)]" class="map-node-box" :data-skill="node.skill.id" :x="nodeBoxes.get(node.skill.id)?.x" :y="nodeBoxes.get(node.skill.id)?.y" :width="nodeBoxes.get(node.skill.id)?.width" :height="nodeBoxes.get(node.skill.id)?.height" :style="{ '--field': color(node.fieldId) }">
                    <button class="map-node" :class="{ 'is-selected': node.skill.id === view.selectedSkillId, 'is-earned': node.status === 'earned', 'is-ready-next': node.readyNext, 'is-bloom-match': bloomMatch(node), 'is-dimmed': dimmed(node), 'is-updated': highlightedIds.includes(node.skill.id) }" type="button" :inert="(detailedMode && !onScreen(node)) || undefined" :tabindex="webMode ? (web.dot(node)?.roving ? 0 : -1) : undefined" :aria-label="nodeText(node).name" :aria-pressed="node.skill.id === view.selectedSkillId" @click="select(node.skill.id)" @pointerenter="web.dotEnter($event, node.skill.id)" @pointerleave="web.dotLeave($event)">
                      <WebGraphDot v-if="webMode && web.dot(node)" :state="web.dot(node)!.state" :selected="web.dot(node)!.selected" :faded="web.dot(node)!.faded" />
                      <template v-else>
                        <span class="skill-name" dir="auto">{{ node.skill.name }}</span><span class="node-evidence"><span v-if="node.status === 'earned'" aria-hidden="true">✓</span><span v-else-if="node.readyNext" aria-hidden="true">◎</span><span v-else aria-hidden="true">○</span><span>{{ nodeText(node).evidence }}</span></span>
                      </template>
                    </button>
                  </foreignObject>
                </AtlasNodeLayer>
              </svg>
              <div v-if="webMode" ref="webNames" class="atlas-web-names"><AtlasNodeLayer v-slot="{ items }" :source="web.nameLayer"><WebGraphNames v-for="names in items" :key="0" :names="names" /></AtlasNodeLayer></div>
              <div ref="grabCover" class="atlas-grab-cover" hidden />
            </div>
            <p class="map-hint" aria-hidden="true">{{ t('skills.atlas.mapHint', { key: searchKey }) }}</p>
            </div>
            <p v-if="webMode && !model.nodes.length" class="map-empty">{{ t('skills.atlas.empty') }}</p>
            <p v-if="webMode" class="map-legend">
              <span><i class="legend-key is-earned" aria-hidden="true" />{{ t('skills.atlas.webLegendEarned') }}</span>
              <span><i class="legend-key is-ring" aria-hidden="true" />{{ t('skills.atlas.webLegendReadyNext') }}</span>
              <span><i class="legend-key is-pale" aria-hidden="true" />{{ t('skills.atlas.webLegendReady') }}</span>
              <span><i class="legend-key is-small" aria-hidden="true" /><i class="legend-key is-large" aria-hidden="true" />{{ t('skills.atlas.webLegendSize') }}</span>
              <span><svg class="legend-line" viewBox="0 0 22 6" aria-hidden="true"><path d="M 2 3 L 20 3" /></svg>{{ t('skills.atlas.webLegendRelated') }}</span>
              <span class="legend-field">{{ t('skills.atlas.legendField') }}</span>
            </p>
            <p :id="`${id}-map-help`" class="map-help" :class="{ 'sr-only': webMode }">{{ t(webMode ? 'skills.atlas.webHelp' : 'skills.atlas.mapHelp', { key: searchKey }) }}</p>
          </template>
        </div>
      </div>
      <aside ref="inspector" class="atlas-inspector" :class="{ 'is-collapsed': view.inspectorCollapsed, 'has-selection': selected }" :aria-label="t('skills.atlas.inspector')">
        <header><span>{{ t('skills.atlas.inspector') }}</span><button type="button" :aria-expanded="!view.inspectorCollapsed" :aria-controls="`${id}-inspector`" @click="update({ inspectorCollapsed: !view.inspectorCollapsed })">{{ t(view.inspectorCollapsed ? 'skills.atlas.expand' : 'skills.atlas.collapse') }}</button></header>
        <div :id="`${id}-inspector`" v-show="!view.inspectorCollapsed" class="inspector-content">
          <template v-if="selected">
            <p class="inspector-field" :style="{ '--field': color(selected.fieldId) }"><i class="field-dot" aria-hidden="true" />{{ fieldName(selected.fieldId) }}</p>
            <h2 ref="inspectorHeading" tabindex="-1" dir="auto">{{ selected.skill.name }}</h2>
            <p class="inspector-status"><span v-if="selected.status === 'earned'" aria-hidden="true">✓ </span><span v-else-if="selected.readyNext" aria-hidden="true">◎ </span>{{ present.state(selected) }}</p>
            <p dir="auto">{{ selected.skill.description }}</p>
            <div class="inspector-bloom"><p>{{ t('skills.bloomSteps.yourLevel') }}</p><BloomSteps v-if="selected.status !== 'earned' || selected.earnedBloom" :earned="selected.earnedBloom?.rank ?? null" :aim="selected.intrinsicBloom ? bloomRank(selected.intrinsicBloom) : null" /><span v-else>{{ status(selected) }}</span></div>
            <div class="inspector-actions"><button class="atlas-primary" type="button" :aria-label="t('skills.atlas.open')" @click="emit('open-skill', selected.skill.id)">{{ t('skills.atlas.open') }} <span aria-hidden="true">↗</span></button><button type="button" @click="emit('learn-skill', selected.skill.id)">{{ t('skills.atlas.learn') }}</button></div>
            <p v-if="!selected.prerequisites.length && selected.skill.prerequisite_count === 0" class="atlas-muted">{{ t('skills.atlas.noPrerequisites') }}</p>
            <p v-else-if="selected.prerequisitesSatisfied" class="atlas-muted">{{ t('skills.atlas.satisfied') }}</p>
            <p v-else-if="selected.prerequisites.some(relation => !relation.loaded) || selected.prerequisites.length < selected.skill.prerequisite_count" class="atlas-muted">{{ t('skills.atlas.incomplete') }}</p>
            <div class="neighborhood-controls"><button type="button" :aria-pressed="view.neighborhood === 'prerequisites'" @click="update({ neighborhood: view.neighborhood === 'prerequisites' ? 'none' : 'prerequisites' })">{{ t('skills.atlas.focusPrerequisites') }}</button><button type="button" :aria-pressed="view.neighborhood === 'dependents'" @click="update({ neighborhood: view.neighborhood === 'dependents' ? 'none' : 'dependents' })">{{ t('skills.atlas.focusDependents') }}</button><button v-if="view.neighborhood !== 'none'" type="button" @click="update({ neighborhood: 'none' })">{{ t('skills.atlas.allConnections') }}</button><label v-if="view.neighborhood !== 'none'"><span>{{ t('skills.atlas.depth') }}</span><select :value="view.neighborhoodDepth" @change="setDepth"><option v-for="depth in ATLAS_DEPTHS" :key="depth" :value="depth">{{ t(DEPTH_KEYS[depth]) }}</option></select></label></div>
            <section v-for="direction in (['prerequisites', 'dependents'] as const)" :key="direction" class="inspector-relations">
              <h3>{{ t(`skills.atlas.${direction}`) }} <span>{{ selected[direction].length }}</span></h3>
              <ul><li v-for="relation in selected[direction]" :key="relation.skillId"><button v-if="relation.loaded" type="button" :aria-label="relationLabel(relation)" @click="selectRelated(relation.skillId)"><strong dir="auto">{{ relation.name }}</strong><small>{{ fieldName(nodesById.get(relation.skillId)?.fieldId ?? null) }} · {{ present.state(relationNode(relation)) }}</small></button><p v-else>{{ relation.name }} · {{ t('skills.atlas.notLoaded') }}</p></li></ul>
              <p v-if="!selected[direction].length" class="atlas-muted">{{ t('skills.atlas.noRelations') }}</p>
            </section>
            <section class="inspector-relations">
              <h3>{{ t('skills.atlas.relatedSkills') }} <span>{{ selected.relations.length }}</span></h3>
              <ul><li v-for="relation in selected.relations" :key="relation.skillId"><button v-if="relation.loaded" type="button" :aria-label="`${relationLabel(relation)}, ${relationTypeText(relation.type)}`" @click="selectRelated(relation.skillId)"><strong dir="auto">{{ relation.name }}</strong><small>{{ fieldName(nodesById.get(relation.skillId)?.fieldId ?? null) }} · {{ present.state(relationNode(relation)) }} · {{ relationTypeText(relation.type) }}</small></button><p v-else>{{ relation.name }} · {{ t('skills.atlas.notLoaded') }} · {{ relationTypeText(relation.type) }}</p></li></ul>
              <p v-if="!selected.relations.length" class="atlas-muted">{{ t('skills.atlas.noRelations') }}</p>
            </section>
          </template>
          <p v-else class="inspector-prompt">{{ t('skills.atlas.selectPrompt') }}</p>
        </div>
      </aside>
      <details class="atlas-list" :open="listOpen" @toggle="listOpen = ($event.target as HTMLDetailsElement).open">
        <summary>{{ t('skills.atlas.list') }} <span>{{ t('skills.atlas.results', { count: matches.length }) }}</span></summary>
        <!-- Memoised: a pan or zoom re-renders the map, never these rows. -->
        <ul ref="list" v-memo="[listedMatches, view.selectedSkillId, view.bloomEmphasis, viewMode, locale, model]" :aria-label="t('skills.atlas.list')" @scroll.passive="listScrolled"><li v-for="node in listedMatches" :key="node.skill.id"><button :class="{ 'is-bloom-match': bloomMatch(node), 'is-ready-next': node.readyNext }" type="button" :style="{ '--field': color(node.fieldId) }" :aria-label="present.accessibleName(node)" :aria-pressed="node.skill.id === view.selectedSkillId" @click="select(node.skill.id, true)"><i class="field-dot" aria-hidden="true" /><span><strong dir="auto">{{ node.skill.name }}</strong><small>{{ fieldName(node.fieldId) }}</small><BloomSteps v-if="node.earnedBloom" class="list-bloom" size="sm" :earned="node.earnedBloom.rank" /></span><span v-if="!node.earnedBloom" class="list-evidence"><span v-if="node.status === 'earned'" aria-hidden="true">✓ </span><span v-else-if="node.readyNext" aria-hidden="true">◎ </span>{{ status(node) }}</span></button></li></ul>
        <button v-if="unlisted > 0" class="list-more" type="button" @click="showMoreMatches(true)">{{ t('skills.atlas.showMoreSkills', { count: Math.min(LIST_WINDOW, unlisted) }) }}</button>
        <p v-if="!matches.length">{{ t('skills.atlas.noResults') }}</p>
      </details>
    </div>
  </section>
</template>

<style scoped>
.atlas { color: var(--app-foreground); font-size: 14px; line-height: 1.5; min-width: 0; container-type: inline-size; }
.atlas button, .atlas input, .atlas select { font: inherit; color: inherit; }
.atlas button { cursor: pointer; min-height: 44px; padding: 8px 12px; border: 1px solid var(--app-border); border-radius: 9px; background: var(--app-card); text-align: start; overflow-wrap: anywhere; }
.atlas button:hover { background: var(--app-muted); }
.atlas button:focus-visible, .atlas input:focus-visible, .atlas select:focus-visible, .atlas summary:focus-visible, .atlas-map:focus-visible { outline: 3px solid var(--app-ring); outline-offset: 2px; }
.atlas button:disabled { opacity: .45; cursor: default; }
.atlas button[aria-pressed=true] { border-color: var(--app-primary); box-shadow: inset 0 0 0 1px var(--app-primary); }
.atlas-feedback.has-feedback { padding: 10px 14px; margin-block-end: 12px; border-inline-start: 3px solid var(--app-primary); background: var(--app-muted); border-radius: 8px; }
.atlas .map-node.is-updated { outline: 2px solid var(--app-primary); outline-offset: -2px; }
.atlas:not(.motion-reduced) .map-node.is-updated { animation: atlas-evidence var(--duration-reveal) ease-out 1; }
@keyframes atlas-evidence { from { box-shadow: inset 0 0 0 5px var(--app-primary); } to { box-shadow: inset 0 0 0 0 transparent; } }
@media (prefers-reduced-motion: reduce) { .atlas .map-node.is-updated { animation: none !important; } }
.atlas-heading { display: flex; align-items: center; justify-content: space-between; gap: 16px; margin-block-end: 20px; }
.atlas-heading-actions { display: flex; flex-wrap: wrap; align-items: center; justify-content: flex-end; gap: 8px; }
/* The view switch: a segmented control whose pressed half is the active view. */
.atlas-view-switch { display: flex; gap: 3px; padding: 3px; border: 1px solid var(--app-border); border-radius: 12px; background: var(--app-card); }
.atlas .atlas-view-switch button { display: flex; align-items: center; justify-content: center; gap: 8px; border: 0; border-radius: 9px; background: transparent; color: var(--app-muted-foreground); font-size: 13px; font-weight: 550; padding: 8px 13px; transition: background-color var(--transition-fast), color var(--transition-fast); }
.atlas .atlas-view-switch button:not([aria-pressed=true]):hover { background: var(--app-muted); color: var(--app-foreground); }
.atlas .atlas-view-switch button[aria-pressed=true] { background: var(--app-primary); color: var(--app-primary-foreground); box-shadow: none; }
.atlas-view-switch svg { width: 16px; height: 16px; flex-shrink: 0; }
.atlas-heading h2 { font-size: 16px; font-weight: 550; }
.atlas-reset svg, .atlas .display-toggle { display: none; }
.display-options { display: contents; }
.atlas-toolbar { display: flex; flex-wrap: wrap; gap: 14px; }
.atlas label { display: flex; flex-direction: column; gap: 6px; font-size: 12px; color: var(--app-muted-foreground); }
.atlas input, .atlas select { min-height: 44px; border: 1px solid var(--app-input); background: var(--app-card); border-radius: 9px; padding: 8px 12px; font-size: 14px; color: var(--app-foreground); min-width: 0; }
.atlas-search { flex: 1; min-width: 200px; }
.atlas-toolbar { position: relative; z-index: 3; }
.atlas-legend { color: var(--app-muted-foreground); font-size: 12px; margin-block: 12px 18px; max-width: 85ch; }
.atlas-workspace { display: grid; grid-template-columns: minmax(0, 1fr) 300px; grid-template-areas: "main side" "list side"; gap: 0 18px; align-items: start; }
.atlas-main { grid-area: main; min-width: 0; }
/* The inspector comes before the full list in the document, so Tab reaches a selected skill's actions straight after the map. */
.atlas-inspector { grid-area: side; }
.atlas-list { grid-area: list; min-width: 0; }
.atlas-fields { display: flex; flex-wrap: wrap; gap: 6px; margin-block-end: 12px; }
/* Positioned, so the words kept for assistive technology stay inside the chip (and inside the row when it scrolls). */
.atlas-fields button { position: relative; font-size: 12px; display: flex; align-items: center; gap: 7px; }
.atlas-fields small { font-size: 11px; color: var(--app-muted-foreground); }
.field-dot { display: inline-block; width: 9px; height: 9px; background: var(--field); border-radius: 50%; flex-shrink: 0; }
.atlas-viewport { border: 1px solid var(--app-border); border-radius: 18px; overflow: hidden; background: var(--app-background); }
.atlas-width-probe { height: 0; }
.atlas-overview { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 16px; padding: 20px; max-height: 680px; overflow: auto; }
.atlas-overview-hint { grid-column: 1 / -1; color: var(--app-muted-foreground); font-size: 13px; }
.field-card { background: var(--app-card); border: 1px solid var(--app-border); border-block-start: 3px solid var(--field); border-radius: 12px; padding: 14px; min-width: 0; }
.atlas .field-title { border: 0; padding: 0; display: flex; justify-content: space-between; align-items: start; gap: 8px; width: 100%; color: var(--field); font-weight: 650; font-size: 18px; background: transparent; }
.field-card > p { font-size: 12px; color: var(--app-muted-foreground); margin-block: 6px; }
.field-progress { height: 3px; background: var(--app-muted); border-radius: 4px; margin-block: 14px; overflow: hidden; }
.field-progress span { display: block; height: 100%; background: var(--field); }
.atlas .field-earned { display: flex; flex-direction: column; gap: 5px; width: 100%; padding: 9px 0; border: 0; border-radius: 4px; background: transparent; }
.field-earned > span:last-child { color: var(--field); font-size: 12px; font-weight: 600; }
.skill-name { display: -webkit-box; -webkit-line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; overflow-wrap: anywhere; font-weight: 600; }
.field-connections { display: flex; flex-wrap: wrap; gap: 4px; margin-block-start: 10px; border-block-start: 1px solid var(--app-border); padding-block-start: 8px; }
.field-connections > span { width: 100%; font-size: 11px; color: var(--app-muted-foreground); }
.atlas .field-connections button { font-size: 11px; padding: 4px 7px; border: 0; }
/* Stays rendered while empty so its live region announces the next focus. */
.map-focus.is-active { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px; padding: 6px 8px 6px 14px; border-block-end: 1px solid var(--app-border); border-inline-start: 3px solid var(--app-primary); background: var(--app-muted); font-size: 13px; }
.map-focus p { min-width: 0; overflow-wrap: anywhere; }
.map-focus button { font-size: 12px; }
.atlas-map { position: relative; touch-action: none; cursor: grab; user-select: none; overflow: clip; background-image: radial-gradient(var(--app-border) .7px, transparent .7px); background-size: 18px 18px; }
.map-region { fill: color-mix(in srgb, var(--field) 5%, var(--app-background)); stroke: color-mix(in srgb, var(--field) 40%, var(--app-border)); stroke-width: 1; }
.region-heading { display: flex; flex-direction: column; gap: 4px; color: var(--field); }
.region-heading strong { font-size: 22px; font-weight: 650; }
.region-heading span { font-size: 12px; color: var(--app-muted-foreground); }
.map-edges { pointer-events: none; }
.map-edge { fill: none; stroke: var(--app-muted-foreground); stroke-width: 1.5; opacity: .28; }
.map-edge.map-edge-active { stroke: var(--app-primary); stroke-width: 2.5; opacity: .9; }
.map-edge-head { fill: var(--app-muted-foreground); opacity: .28; }
.map-edge-head.map-edge-active { fill: var(--app-primary); opacity: .9; }
.atlas .map-node { box-sizing: border-box; margin: 4px; width: calc(100% - 8px); height: calc(100% - 8px); border-inline-start: 4px solid var(--field); border-radius: 12px; display: flex; flex-direction: column; justify-content: space-between; gap: 6px; padding: 10px 12px; background: var(--app-card); font-size: 14px; line-height: 1.35; }
.node-evidence { display: flex; gap: 6px; color: var(--field); font-size: 13px; font-weight: 650; }
.map-node.is-dimmed .skill-name { color: var(--app-muted-foreground); font-weight: 400; }
/* Ready next: every prerequisite earned. Stronger than Ready, weaker than selection. */
.atlas .map-node.is-ready-next { border-color: var(--field); border-inline-start-width: 7px; background: color-mix(in srgb, var(--field) 10%, var(--app-card)); }
.atlas .map-node.is-selected { border-color: var(--app-primary); box-shadow: inset 0 0 0 2px var(--app-primary); }
.atlas-canvas { position: absolute; top: 0; left: 0; display: block; overflow: visible; will-change: transform; }
.atlas-grab-cover { position: absolute; inset: 0; cursor: grabbing; }
.atlas-grab-cover[hidden] { display: none; }
.map-help { padding: 10px 14px; color: var(--app-muted-foreground); font-size: 12px; border-block-start: 1px solid var(--app-border); }
/* In both views the edges are hidden at once while nodes travel (their old curves fade out on a copy), then fade back in at their new places. */
.atlas-map .map-edges { transition: opacity var(--transition-base); }
.atlas-map.is-switching .map-edges { opacity: 0; transition: none; }
.atlas-canvas-leaving { pointer-events: none; }
/* A travelling node resizes about its centre. */
.map-node-box { transform-box: fill-box; transform-origin: center; }
/* Simple: the same node elements wear a dot skin, placed in screen pixels on a still canvas; the web graph takes every gesture. */
.atlas-map.is-web { height: var(--web-map-height, min(560px, 64vh)); touch-action: none; background-image: none; }
/*
 * In Simple a node is the dot's transparent button, placed and sized by
 * useWebGraph; the dot is drawn in the canvas (WebGraphDots). Its skin shows
 * only while nodes travel between views, when the drawn dots are hidden with
 * the edges. The box lets the pointer through around the button.
 */
.atlas-map.is-web .map-node-box { overflow: visible; pointer-events: none; }
.atlas-map.is-web:not(.is-switching) .map-node .web-skin { visibility: hidden; }
/*
 * The Detailed map's compositor hint costs more than it saves in Simple: with
 * 1,500 node boxes on one composited canvas, every zoom out re-layerizes all
 * of them (about 35 ms at CI speed). A Simple pan is cheap without it.
 */
.atlas-map.is-web .atlas-canvas { will-change: auto; }
.atlas-map.is-web .map-node { pointer-events: auto; }
.atlas-web-names { position: absolute; top: 0; left: 0; width: 0; height: 0; pointer-events: none; }
.atlas .atlas-map.is-web .map-node { display: grid; grid-template: 100% / 100%; place-items: center; box-sizing: border-box; width: 100%; height: 100%; min-height: 0; margin: 0; padding: 0; border: 0; border-radius: 50%; background: transparent; box-shadow: none; overflow: visible; }
.atlas .atlas-map.is-web .map-node:focus-visible { outline: 3px solid var(--app-ring); outline-offset: 2px; }
/* Simple chrome: compact rows, so the graph starts high on the screen. */
.atlas.is-web .atlas-heading { margin-block-end: 12px; }
.atlas-toolbar.is-web { align-items: center; gap: 8px 12px; margin-block-end: 10px; }
.atlas-toolbar.is-web .atlas-search { flex: 1 1 220px; min-width: 180px; }
.atlas .atlas-toolbar.is-web > button { min-height: 36px; padding: 5px 10px; font-size: 13px; }
.atlas-toolbar.is-web .atlas-search :deep(input) { min-height: 36px; padding-block: 5px; font-size: 13px; }
.web-tools { display: flex; flex-wrap: nowrap; align-items: center; gap: 10px; }
.web-tool-group { display: flex; flex-wrap: nowrap; align-items: center; gap: 4px; }
.atlas .web-tool-group button { min-height: 36px; padding: 5px 10px; font-size: 13px; white-space: nowrap; }
/* Whole graph or around the selection: one choice of two, drawn as one control. */
.web-tool-group.is-segmented { gap: 0; }
.atlas .web-tool-group.is-segmented button:first-child { border-start-end-radius: 0; border-end-end-radius: 0; }
.atlas .web-tool-group.is-segmented button:last-child { border-start-start-radius: 0; border-end-start-radius: 0; margin-inline-start: -1px; }
.atlas .web-tool-group.is-segmented button[aria-pressed=true] { position: relative; background: color-mix(in srgb, var(--app-primary) 10%, var(--app-card)); }
.atlas .web-depth select { min-height: 36px; padding: 5px 8px; font-size: 13px; }
/* Every field stays in sight: the chips wrap rather than scroll out of view. */
.atlas-fields.is-web { margin-block-end: 8px; }
.atlas .atlas-fields.is-web button { flex-shrink: 0; min-height: 30px; padding: 2px 10px; border-radius: 999px; white-space: nowrap; }
.atlas-stage { position: relative; }
/* How the map moves, where a learner looks first: it never takes the pointer. */
.map-hint { position: absolute; inset-block-end: 8px; inset-inline-start: 10px; margin: 0; padding: 2px 9px; border-radius: 999px; background: color-mix(in srgb, var(--app-background) 82%, transparent); color: var(--app-muted-foreground); font-size: 11px; pointer-events: none; }
@media (pointer: coarse) { .map-hint { display: none; } }
.inspector-content h2:focus { outline: none; }
.inspector-content h2:focus-visible { outline: 3px solid var(--app-ring); outline-offset: 4px; border-radius: 4px; }
.legend-key.is-ring { border: 2px solid var(--app-muted-foreground); }
.legend-key.is-pale { border: 0; background: color-mix(in srgb, var(--app-muted-foreground) 30%, var(--app-background)); }
.legend-key.is-small, .legend-key.is-large { border: 0; background: var(--app-muted-foreground); }
.legend-key.is-small { width: 7px; height: 7px; }
.legend-key.is-large { width: 13px; height: 13px; }
.legend-line { width: 22px; height: 6px; flex-shrink: 0; }
.legend-line path { fill: none; stroke: var(--app-muted-foreground); stroke-width: 1.5; stroke-dasharray: 2 3; stroke-linecap: round; }
.map-empty { padding: 14px; color: var(--app-muted-foreground); }
.map-legend { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 16px; padding: 10px 14px; border-block-start: 1px solid var(--app-border); color: var(--app-muted-foreground); font-size: 12px; }
.map-legend span { display: inline-flex; align-items: center; gap: 6px; }
.legend-key { display: inline-block; box-sizing: border-box; width: 12px; height: 12px; border-radius: 50%; border: 1.5px solid var(--app-muted-foreground); }
.legend-key.is-earned { background: var(--app-muted-foreground); }
.map-legend .legend-field { margin-inline-start: auto; }
.atlas-list { margin-block-start: 16px; border: 1px solid var(--app-border); border-radius: 12px; background: var(--app-card); }
.atlas-list summary { cursor: pointer; padding: 14px; font-weight: 600; }
.atlas-list summary span { display: inline-block; margin-inline-start: 10px; font-size: 12px; font-weight: 400; color: var(--app-muted-foreground); }
.atlas ul { list-style: none; padding: 0; margin: 0; }
.atlas-list ul { max-height: 330px; overflow: auto; padding: 0 8px 8px; }
.atlas .atlas-list li button { width: 100%; display: flex; align-items: center; gap: 12px; border: 0; border-block-start: 1px solid var(--app-border); border-radius: 0; }
.atlas .list-more { display: block; margin: 0 8px 8px; width: calc(100% - 16px); text-align: center; font-size: 13px; }
.atlas-list strong, .atlas-list small { display: block; }
.atlas-list strong { font-size: 13px; font-weight: 550; }
.atlas-list small { color: var(--app-muted-foreground); font-size: 11px; }
.atlas .atlas-list li button.is-ready-next { background: color-mix(in srgb, var(--field) 8%, var(--app-card)); }
.is-ready-next .list-evidence { font-weight: 650; }
.list-evidence { margin-inline-start: auto; font-size: 12px; flex-shrink: 0; max-width: 42%; color: var(--field); }
.bloom-summary { margin-block-end: 12px; padding: 10px 12px; border-inline-start: 3px solid var(--app-primary); background: var(--app-muted); border-radius: 8px; font-size: 13px; }
.atlas button.is-bloom-match { background: var(--app-muted); outline: 2px solid var(--app-primary); outline-offset: -2px; }
.atlas .field-earned.is-bloom-match { padding-inline: 8px; }
.atlas button.is-bloom-match:focus-visible { outline-offset: 2px; outline-width: 3px; }
.atlas-inspector { background: var(--app-card); border: 1px solid var(--app-border); border-radius: 16px; position: sticky; top: 12px; overflow: hidden; }
.atlas-inspector > header { display: flex; justify-content: space-between; align-items: center; gap: 8px; padding: 10px 14px; border-block-end: 1px solid var(--app-border); font-size: 11px; color: var(--app-muted-foreground); }
.atlas-inspector > header button { font-size: 11px; padding: 5px 7px; }
.inspector-content { padding: 20px; max-height: min(760px, calc(100dvh - 100px)); overflow: auto; overflow-wrap: anywhere; }
.inspector-field { color: var(--field); display: flex; align-items: center; gap: 7px; font-size: 12px; }
.inspector-content h2 { font-size: 24px; line-height: 1.2; letter-spacing: -.03em; font-weight: 650; margin-block: 14px 10px; }
.inspector-status { font-weight: 650; margin-block-end: 10px; }
.inspector-content > p { font-size: 13px; }
.inspector-bloom { background: var(--app-background); border-radius: 10px; padding: 12px; margin-block: 18px; font-size: 13px; font-weight: 600; }
.inspector-bloom > p { color: var(--app-muted-foreground); font-size: 11px; font-weight: 400; margin-block-end: 8px; }
.list-bloom { margin-block-start: 5px; }
.inspector-actions, .neighborhood-controls { display: flex; flex-direction: column; gap: 8px; margin-block: 14px; }
.atlas .atlas-primary { background: var(--app-primary); color: var(--app-primary-foreground); border-color: var(--app-primary); display: flex; justify-content: space-between; }
.neighborhood-controls button { font-size: 12px; }
.inspector-relations { border-block-start: 1px solid var(--app-border); padding-block-start: 14px; margin-block-start: 16px; }
.inspector-relations h3 { display: flex; justify-content: space-between; font-size: 13px; font-weight: 650; }
.atlas .inspector-relations button { width: 100%; border: 0; padding: 10px 0; }
.inspector-relations strong, .inspector-relations small { display: block; }
.inspector-relations strong { font-size: 13px; font-weight: 550; }
.inspector-relations small, .atlas-muted, .inspector-prompt { color: var(--app-muted-foreground); font-size: 12px; }
.inspector-relations p { font-size: 12px; margin-block-start: 8px; }
/*
 * Simple with room to spare: the graph takes the whole width, and the inspector
 * floats over its end edge only while a skill is selected, so selecting never
 * resizes the graph or moves what is under the pointer.
 */
@container (min-width: 860px) {
  .atlas.is-web .atlas-workspace { grid-template-columns: minmax(0, 1fr); grid-template-areas: "main" "list"; }
  .atlas.is-web .atlas-inspector { grid-area: main; justify-self: end; align-self: start; display: flex; flex-direction: column; width: 300px; max-height: calc(var(--web-map-height, 560px) - 24px); margin: 12px; position: relative; top: auto; z-index: 2; box-shadow: 0 8px 28px color-mix(in srgb, var(--app-foreground) 16%, transparent); }
  .atlas.is-web .atlas-inspector:not(.has-selection) { display: none; }
  .atlas.is-web .inspector-content { flex: 1; min-height: 0; max-height: none; }
}
@media (max-width: 1000px) { .atlas-workspace { grid-template-columns: minmax(0, 1fr) 270px; column-gap: 12px; } .atlas-overview { grid-template-columns: 1fr; padding: 14px; } }
@media (max-width: 700px), (pointer: coarse) and (max-height: 500px) and (max-width: 950px) {
  .atlas-workspace { display: flex; flex-direction: column; }
  .atlas-main, .atlas-inspector, .atlas-list { width: 100%; }
  /* On screen the inspector stays the sheet at the bottom, under the list. */
  .atlas-inspector { order: 1; }
  .atlas-heading { flex-direction: column; align-items: stretch; gap: 12px; margin-block-end: 16px; }
  .atlas-heading h2 { font-size: 17px; }
  .atlas-heading-actions { display: grid; grid-template-columns: minmax(0, 1fr) 44px; gap: 8px; }
  .atlas-view-switch { min-width: 0; }
  .atlas .atlas-view-switch button { flex: 1; min-width: 0; padding-inline: 4px; gap: 4px; }
  .atlas .atlas-reset { display: grid; place-items: center; padding: 0; }
  .atlas-reset svg { display: block; width: 18px; height: 18px; }
  .atlas-reset span { display: none; }
  .atlas .atlas-toolbar { display: flex; gap: 8px; align-items: end; margin-block-end: 14px; }
  .atlas-toolbar .atlas-search, .atlas-toolbar.is-web .atlas-search { flex: 1 1 10rem; min-width: 0; }
  .atlas .display-toggle { display: inline-flex; align-items: center; gap: 6px; }
  .atlas-toolbar .display-options, .atlas-legend { display: none; }
  .atlas-toolbar.display-open .display-options { display: grid; width: 100%; gap: 12px; padding: 12px; background: var(--app-muted); border-radius: 12px; }
  .atlas-legend.display-open { display: block; }
  .web-tools, .web-tool-group { flex-wrap: wrap; gap: 8px; }
  .atlas .web-tool-group button, .atlas .web-depth select, .atlas .atlas-fields.is-web button { min-height: 44px; }
  .atlas-toolbar.is-web .atlas-search :deep(input) { min-height: 44px; }
  .atlas-fields { flex-wrap: nowrap; overflow-x: auto; padding-block: 3px 6px; gap: 8px; }
  .atlas-fields button { flex-shrink: 0; }
  .atlas-fields button { max-width: 230px; }
  .atlas-overview { padding: 16px; gap: 18px; max-height: none; }
  .atlas-map.is-web { height: clamp(280px, 55dvh, 540px); }
  .atlas-inspector:not(.has-selection) { display: none; }
  .atlas-inspector { position: sticky; top: auto; bottom: 0; z-index: 2; border-radius: 16px; box-shadow: 0 -4px 22px color-mix(in srgb, var(--app-foreground) 16%, transparent); }
  .atlas-inspector > header { padding-block: 4px; }
  .inspector-content { max-height: 32dvh; padding: 16px; }
}
/*
 * Fill: one screen that never scrolls. The owner sets the height. Desktop puts
 * the list beside the graph, each scrolling on its own; the inspector floats
 * over the graph. A phone gives the graph the screen and the list becomes a
 * sheet at the bottom, under a shorter inspector.
 */
.atlas.is-fill { height: 100%; display: flex; flex-direction: column; }
.atlas.is-fill .atlas-heading { margin-block-end: 10px; }
/* Filling one screen, the field row scrolls sideways instead of wrapping and the Detailed legend sits closer, leaving the height to the map. */
.atlas.is-fill .atlas-fields { flex-wrap: nowrap; overflow-x: auto; scrollbar-width: thin; padding-block: 2px 4px; }
.atlas.is-fill .atlas-fields button { flex-shrink: 0; white-space: nowrap; }
.atlas.is-fill .atlas-legend { margin-block: 4px 8px; }
.atlas.is-fill .atlas-workspace { flex: 1; min-height: 0; grid-template-columns: 270px minmax(0, 1fr); grid-template-rows: minmax(0, 1fr); grid-template-areas: "list main"; gap: 0 12px; align-items: stretch; }
.atlas.is-fill .atlas-list { margin: 0; height: 100%; min-height: 0; overflow: auto; overscroll-behavior: contain; }
.atlas.is-fill .atlas-list summary { position: sticky; top: 0; z-index: 1; background: var(--app-card); border-block-end: 1px solid var(--app-border); }
.atlas.is-fill .atlas-list ul { max-height: none; overflow: visible; }
.atlas.is-fill .atlas-main { display: flex; flex-direction: column; min-height: 0; height: 100%; }
.atlas.is-fill .atlas-viewport { flex: 1; min-height: 0; display: flex; flex-direction: column; }
.atlas.is-fill .atlas-stage { flex: 1; min-height: 0; }
.atlas.is-fill .atlas-map.is-web { height: 100%; }
.atlas.is-fill:not(.is-web) .atlas-viewport { overflow: auto; overscroll-behavior: contain; }
.atlas.is-fill .atlas-inspector { grid-area: main; justify-self: end; align-self: start; display: flex; flex-direction: column; width: 300px; max-height: calc(100% - 24px); margin: 12px; position: relative; top: auto; z-index: 2; box-shadow: 0 8px 28px color-mix(in srgb, var(--app-foreground) 16%, transparent); }
.atlas.is-fill .atlas-inspector:not(.has-selection) { display: none; }
.atlas.is-fill .inspector-content { flex: 1; min-height: 0; max-height: none; }
@media (max-width: 700px), (pointer: coarse) and (max-height: 500px) and (max-width: 950px) {
  .atlas.is-fill .atlas-heading { gap: 8px; margin-block-end: 8px; }
  .atlas.is-fill .atlas-heading h2 { display: none; }
  .atlas.is-fill .atlas-toolbar { margin-block-end: 8px; }
  .atlas.is-fill .atlas-fields { margin-block-end: 6px; }
  .atlas.is-fill .atlas-workspace { display: flex; flex-direction: column; position: relative; }
  .atlas.is-fill .atlas-main { flex: 1; }
  .atlas.is-fill .map-legend { display: none; }
  .atlas.is-fill .atlas-list { position: absolute; inset-inline: 8px; bottom: 8px; width: auto; height: auto; max-height: 55%; z-index: 3; border-radius: 14px; box-shadow: 0 -4px 22px color-mix(in srgb, var(--app-foreground) 16%, transparent); }
  .atlas.is-fill .atlas-list summary { padding: 10px 14px; }
  .atlas.is-fill .atlas-inspector { position: absolute; inset-inline: 8px; bottom: 8px; width: auto; max-height: none; margin: 0; z-index: 4; }
  .atlas.is-fill .inspector-content { max-height: 24dvh; }
  .atlas.is-fill .inspector-content h2 { font-size: 19px; margin-block: 6px 4px; }
}
</style>

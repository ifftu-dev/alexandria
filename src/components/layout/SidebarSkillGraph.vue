<script setup lang="ts">
/**
 * The sidebar's skill graph: the Web graph in compact form, fully working in
 * place. It shares the expanded graph's view state (`'modal'`) for selection,
 * field focus and the Names, Arrows and Related toggles, and the dragged dots
 * of every Web surface; it keeps its own camera.
 */
import { computed, onMounted, useId, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { atlasFieldColor, createAtlasPresenter } from '@/components/skills/atlasPresentation'
import WebGraph from '@/components/skills/WebGraph.vue'
import { webSidebarSubset } from '@/utils/webGeometry'
import { useSkillAtlas } from '@/composables/useSkillAtlas'
import { useSkillAtlasActions } from '@/composables/useSkillAtlasActions'
import type { AtlasField, AtlasNode } from '@/utils/skillAtlas'

const { t } = useI18n()
const present = createAtlasPresenter(t)
const atlas = useSkillAtlas()
const { model, isLoading, error, modalView: view, webGraph, webPositions, sidebarWebCamera } = atlas
// Open skill returns to the expanded graph only when it was open, so from here it returns to the sidebar as it was.
const { openSkill, actionError } = useSkillAtlasActions('modal')
onMounted(() => { void atlas.ensureLoaded() })
const summaryId = useId()
const summary = computed(() => model.value ? t('skills.atlas.sidebar.summary', model.value.counts) : '')
/** The whole graph up to the node limit; above it, the earned skills and their neighbours, or the starting points. */
const subset = computed(() => {
  if (!model.value || !webGraph.value) return null
  const earned = new Set(model.value.nodes.filter(node => node.status === 'earned').map(node => node.skill.id))
  const part = webSidebarSubset(webGraph.value, earned)
  return part.partial ? { ids: part.ids, start: earned.size === 0 } : null
})
const selected = computed<AtlasNode | null>(() => {
  const id = view.value.selectedSkillId
  return id ? model.value?.nodeById.get(id) ?? null : null
})
function stateWords(node: AtlasNode): string {
  return node.status === 'earned' ? t('skills.atlas.sidebar.captionEarned', { level: present.evidence(node) }) : present.state(node)
}
function expand(): void { atlas.setModalOpen(true) }
/** Expand from the caption: the expanded graph opens on the selection with its inspector showing. */
function expandSelected(): void {
  atlas.updateView('modal', { inspectorCollapsed: false })
  atlas.setModalOpen(true)
}
function select(id: string | null): void { atlas.updateView('modal', { selectedSkillId: id }) }
/** A double click on the graph, or Enter on its selected dot, opens the expanded graph: on that skill with its inspector showing, or as it was left. */
function opened(id: string | null): void {
  if (!id) { expand(); return }
  select(id)
  expandSelected()
}

// Field focus, shared with the expanded graph: other fields fade and this camera fits the field.
const fieldFocused = computed(() => view.value.focusedFieldId !== null || view.value.unassignedFocused)
function pressed(field: AtlasField): boolean { return fieldFocused.value && field.id === view.value.focusedFieldId }
const focusIds = computed<ReadonlySet<string> | null>(() => {
  if (!fieldFocused.value) return null
  const field = model.value?.fields.find(pressed)
  return field ? new Set(field.nodeIds) : null
})
function toggleField(field: AtlasField): void {
  const focus = !pressed(field)
  // The expanded graph frames the new focus afresh too.
  atlas.updateView('modal', { focusedFieldId: focus ? field.id : null, unassignedFocused: focus && field.id === null, camera: null, webCamera: null })
}
/** Restores this camera and every dragged dot; the selection stays. */
function reset(): void {
  atlas.setSidebarWebCamera(null)
  atlas.resetWebPositions()
}
watch([() => view.value.focusedFieldId, () => view.value.unassignedFocused], () => atlas.setSidebarWebCamera(null))
function fieldKey(field: AtlasField): string { return field.id ?? 'unassigned' }
</script>

<template>
  <section class="sidebar-atlas" :aria-label="t('skills.atlas.title')">
    <template v-if="model">
      <div class="sidebar-web">
        <!-- Floats over the graph's corner, so the graph keeps the whole widget; a double click on the graph opens it too. -->
        <button class="web-float web-expand" type="button" :aria-label="t('skills.graph.expandTitle')" :title="t('skills.graph.expandTitle')" @click="expand()">
          <svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M9.5 2.5h4v4M13.5 2.5 9 7M6.5 13.5h-4v-4M2.5 13.5 7 9" /></svg>
        </button>
        <WebGraph compact :model="model" :positions="webPositions" :label="t('skills.atlas.sidebar.graph')" :described-by="summaryId"
          :selected-id="view.selectedSkillId" :names="view.webNames" :arrows="view.webArrows" :related="view.webRelated" :camera="sidebarWebCamera"
          :match-ids="focusIds" :fit-ids="focusIds" :shown-ids="subset?.ids ?? null"
          @select="select" @open="opened" @update:camera="atlas.setSidebarWebCamera" @drag="atlas.setWebPositions" />
        <p :id="summaryId" class="sr-only">{{ summary }}</p>
        <button class="web-float web-reset" type="button" :aria-label="t('skills.atlas.sidebar.resetLabel')" @click="reset">{{ t('skills.atlas.sidebar.reset') }}</button>
      </div>
      <p v-if="subset" class="partial">{{ t(subset.start ? 'skills.atlas.sidebar.partialStart' : 'skills.atlas.sidebar.partial', { shown: subset.ids.size, total: model.counts.total }) }}</p>
      <div class="sidebar-caption">
        <template v-if="selected">
          <p class="caption-skill"><span class="caption-name" dir="auto">{{ selected.skill.name }}</span> <span>{{ stateWords(selected) }}</span></p>
          <div class="caption-actions">
            <button type="button" :aria-label="t('skills.atlas.sidebar.openLabel', { name: selected.skill.name })" @click="openSkill(selected.skill.id)">{{ t('skills.atlas.open') }}</button>
            <button type="button" :aria-label="t('skills.atlas.sidebar.expandLabel', { name: selected.skill.name })" @click="expandSelected">{{ t('skills.atlas.sidebar.expand') }} <span aria-hidden="true">↗</span></button>
          </div>
        </template>
        <p v-else>{{ t('skills.atlas.fieldCounts', model.counts) }}</p>
        <p v-if="actionError" role="alert">{{ actionError }}</p>
      </div>
      <ul class="sidebar-fields">
        <li v-for="field in model.fields" :key="fieldKey(field)" :style="{ '--field': atlasFieldColor(field) }">
          <button class="field-name" type="button" :aria-pressed="pressed(field)" @click="toggleField(field)">
            <i class="field-dot" aria-hidden="true" /><span dir="auto">{{ present.fieldName(field) }}</span>
            <small>{{ t('skills.atlas.fieldEarned', { earned: field.earned, total: field.total }) }}</small>
          </button>
        </li>
      </ul>
    </template>
    <p v-else-if="isLoading" role="status">{{ t('skills.visibility.loading') }}</p>
    <p v-else>{{ t('skills.graph.noSkillsLoaded') }}</p>
    <div v-if="error" role="alert"><p>{{ error }}</p><button type="button" @click="atlas.refresh('retry')">{{ t('common.actions.retry') }}</button></div>
  </section>
</template>

<style scoped>
.sidebar-atlas { min-width: 0; color: var(--app-foreground); font-size: 12px; line-height: 1.5; }
.sidebar-atlas button { text-align: start; min-height: 36px; width: 100%; border-radius: 6px; padding: 6px; overflow-wrap: anywhere; }
.sidebar-atlas button:hover { background: var(--app-muted); }
.sidebar-atlas p { color: var(--app-muted-foreground); font-size: 11px; margin: 4px 6px; }
.sidebar-web { position: relative; border-block-end: 1px solid var(--app-border); overflow: hidden; --web-graph-height: 180px; }
/* The graph's two controls float over its corners, half see-through until the pointer or focus reaches them, so they never hide the dots under them. */
.sidebar-atlas .web-float { position: absolute; z-index: 1; width: auto; border: 1px solid color-mix(in srgb, var(--app-border) 70%, transparent); background: color-mix(in srgb, var(--app-background) 62%, transparent); color: var(--app-muted-foreground); -webkit-backdrop-filter: blur(3px); backdrop-filter: blur(3px); opacity: .78; transition: opacity var(--transition-fast), background-color var(--transition-fast), color var(--transition-fast); }
.sidebar-atlas .web-float:hover, .sidebar-atlas .web-float:focus-visible { background: var(--app-background); color: var(--app-foreground); opacity: 1; }
.sidebar-atlas .web-expand { inset-block-start: 4px; inset-inline-end: 4px; display: grid; place-items: center; width: 28px; min-height: 28px; padding: 0; border-radius: 8px; }
.web-expand svg { width: 14px; height: 14px; }
.sidebar-atlas .web-reset { inset-block-end: 4px; inset-inline-end: 4px; min-height: 24px; padding: 2px 8px; border-radius: 999px; font-size: 11px; line-height: 1.2; }
.sidebar-caption { margin-block: 4px; }
.sidebar-caption .caption-skill { display: flex; flex-wrap: wrap; column-gap: 6px; }
.caption-name { min-width: 0; color: var(--app-foreground); font-weight: 600; font-size: 12px; overflow-wrap: anywhere; }
.caption-actions { display: flex; gap: 4px; margin: 2px 6px 0; }
.sidebar-atlas .caption-actions button { width: auto; min-height: 28px; padding: 3px 10px; border: 1px solid var(--app-border); font-weight: 600; }
.sidebar-fields { list-style: none; margin: 2px 0 0; padding: 0; max-height: 7.75rem; overflow-y: auto; }
.sidebar-atlas .field-name { display: flex; align-items: center; gap: 6px; min-height: 28px; padding: 3px 6px; }
.field-name > span { flex: 1; min-width: 0; font-weight: 600; }
.field-name small { color: var(--app-muted-foreground); font-size: 11px; white-space: nowrap; }
.sidebar-atlas .field-name:hover { background: transparent; }
.field-name:is(:hover, :focus-visible, [aria-pressed="true"]) .field-dot {
  box-shadow: 0 0 0 3px color-mix(in srgb, var(--field) 24%, transparent);
}
.field-name[aria-pressed="true"] > span { font-weight: 700; }
.field-dot { flex: none; width: 8px; height: 8px; border-radius: 50%; background: var(--field); }
</style>

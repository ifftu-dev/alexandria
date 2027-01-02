<script setup lang="ts">
// Finding a note: search, the place to look in, and the notes there.
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton, EmptyState } from '@/components/ui'
import { notePlace } from '@/composables/useNotes'
import type { NoteFilter, NoteOrder, NotesOverview, NoteSummary } from '@/types'
import { timeAgo } from '@/utils/timeAgo'
import NoteIcon from './NoteIcon.vue'

const props = defineProps<{
  notes: readonly NoteSummary[]
  overview: NotesOverview
  selected: string | null
  loading: boolean
  more: boolean
}>()
const filter = defineModel<NoteFilter>('filter', { required: true })
const order = defineModel<NoteOrder>('order', { required: true })
const query = defineModel<string>('query', { required: true })
const emit = defineEmits<{ select: [note: NoteSummary], more: [] }>()

const { t, locale } = useI18n()

/** The collection as a select's value: a course's id, or the name of another place. */
const place = computed({
  get: () => filter.value.kind === 'course' ? `course:${filter.value.course_id}` : filter.value.kind,
  set: (value: string) => {
    filter.value = value.startsWith('course:')
      ? { kind: 'course', course_id: value.slice('course:'.length) }
      : { kind: value as 'all' | 'inbox' | 'trash' }
  },
})
const courses = computed(() => props.overview.courses.filter(c =>
  c.count > 0 || (filter.value.kind === 'course' && filter.value.course_id === c.course_id)))

const marks = (text: string) => text.split(/\u0002([^\u0003]*)\u0003/)
const age = (note: NoteSummary) => timeAgo(Date.parse(note.updated_at) / 1000, locale.value)

const end = ref<HTMLElement | null>(null)
let observer: IntersectionObserver | undefined
watch(end, (el) => {
  observer?.disconnect()
  if (!el || typeof IntersectionObserver === 'undefined') return
  observer = new IntersectionObserver(([entry]) => { if (entry?.isIntersecting) emit('more') }, { rootMargin: '400px' })
  observer.observe(el)
})
onBeforeUnmount(() => observer?.disconnect())
</script>

<template>
  <section class="flex min-h-0 min-w-0 flex-col" :aria-label="t('notes.list.label')">
    <div class="space-y-3 border-b border-border p-4">
      <label class="flex items-center gap-2 rounded-lg border border-border bg-background px-3 text-muted-foreground focus-within:border-primary">
        <NoteIcon name="search" />
        <input
          v-model="query"
          type="search"
          data-testid="notes-search"
          class="h-10 w-full min-w-0 bg-transparent text-sm text-foreground outline-none"
          :aria-label="t('notes.list.search')"
          :placeholder="t('notes.list.search')"
        >
      </label>
      <div class="flex items-center justify-between gap-2 text-sm">
        <select v-model="place" data-testid="notes-place" class="min-w-0 max-w-[65%] truncate bg-card py-1 font-semibold text-foreground" :aria-label="t('notes.list.place')">
          <option value="all">{{ t('notes.list.all', { count: overview.all }) }}</option>
          <option value="inbox">{{ t('notes.list.counted', { name: t('notes.inbox'), count: overview.inbox }) }}</option>
          <option value="trash">{{ t('notes.list.counted', { name: t('notes.trash'), count: overview.trash }) }}</option>
          <optgroup v-if="courses.length" :label="t('notes.list.courses')">
            <option v-for="c in courses" :key="c.course_id" :value="`course:${c.course_id}`">{{ t('notes.list.counted', { name: c.title, count: c.count }) }}</option>
          </optgroup>
        </select>
        <select v-if="!query.trim()" v-model="order" class="bg-card py-1 text-xs text-muted-foreground" :aria-label="t('notes.list.sort')">
          <option value="recent">{{ t('notes.list.recent') }}</option>
          <option value="title">{{ t('notes.list.byTitle') }}</option>
        </select>
      </div>
      <div class="flex items-center justify-between gap-2 text-xs text-muted-foreground">
        <button
          v-for="kind in (['inbox', 'trash'] as const)"
          :key="kind"
          type="button"
          class="flex min-h-8 items-center gap-1.5 hover:text-primary-text"
          :class="{ 'font-medium text-primary-text': filter.kind === kind }"
          :aria-pressed="filter.kind === kind"
          @click="filter = { kind: filter.kind === kind ? 'all' : kind }"
        >
          <NoteIcon :name="kind" />{{ t(`notes.${kind}`) }}<template v-if="overview[kind]"> · {{ overview[kind] }}</template>
        </button>
      </div>
      <slot />
    </div>
    <div class="list flex-1 overscroll-contain md:overflow-y-auto">
      <ul>
        <li v-for="note in notes" :key="note.id">
          <button
            type="button"
            class="item block w-full border-b border-border px-4 py-4 text-start hover:bg-muted"
            :class="{ chosen: note.id === selected }"
            :aria-current="note.id === selected || undefined"
            data-testid="note-row"
            @click="emit('select', note)"
          >
            <span class="flex items-center gap-2 text-xs text-muted-foreground">
              <NoteIcon v-if="note.pinned" name="pin" class="text-primary-text" />
              <span class="truncate">{{ note.course_title ?? t('notes.inbox') }}</span>
              <span class="ms-auto whitespace-nowrap">{{ age(note) }}</span>
            </span>
            <span class="mt-1.5 line-clamp-2 break-words text-sm font-semibold text-foreground" dir="auto">{{ note.heading }}</span>
            <span v-if="note.preview" class="mt-1 line-clamp-2 break-words text-sm text-muted-foreground" dir="auto">
              <template v-for="(part, i) in marks(note.preview)" :key="i"><mark v-if="i % 2" class="rounded-sm bg-primary/20 text-foreground">{{ part }}</mark><template v-else>{{ part }}</template></template>
            </span>
            <span v-if="note.video_timestamp_seconds !== null" class="mt-1 block truncate text-xs text-primary-text">▶ {{ notePlace(note) }}</span>
            <span v-if="note.conflict_of" class="mt-1 flex items-center gap-1 text-xs font-medium text-warning-text"><NoteIcon name="versions" class="size-3.5" />{{ t('notes.conflict.badge') }}</span>
          </button>
        </li>
      </ul>
      <EmptyState v-if="!notes.length && !loading" compact illustration="search" class="p-6" :title="query.trim() ? t('notes.list.noMatches') : t('notes.list.nothingHere')">
        <template #action>
          <AppButton size="sm" variant="outline" @click="query = ''; filter = { kind: 'all' }">{{ t('notes.list.showAll') }}</AppButton>
        </template>
      </EmptyState>
      <div v-if="more" ref="end" class="p-3 text-center">
        <AppButton size="sm" variant="ghost" @click="emit('more')">{{ t('notes.list.more') }}</AppButton>
      </div>
    </div>
  </section>
</template>

<style scoped>
.item { touch-action: manipulation; }
@media (min-width: 768px) {
  .chosen { background: color-mix(in srgb, var(--app-primary) 8%, transparent); box-shadow: inset 3px 0 var(--app-primary); }
  [dir='rtl'] .chosen { box-shadow: inset -3px 0 var(--app-primary); }
}
</style>

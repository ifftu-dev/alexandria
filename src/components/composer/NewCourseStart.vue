<script setup lang="ts">
// The New course page: four ways to start, the details form, and the
// learner's card as it will look, drawn with the real cover generator.
// Creating is the composer's job; this page says what to create from.
import { computed, onMounted, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { useProfiles } from '@/composables/useProfiles'
import { AppButton, AppInput, AppTextarea } from '@/components/ui'
import CourseCard from '@/components/course/CourseCard.vue'
import CourseThumb from '@/components/course/CourseThumb.vue'
import PackagePicker from '@/components/composer/PackagePicker.vue'
import { launchables } from '@/components/course/package/packageTree'
import { COVER_PALETTE_IDS, COVER_PALETTES, generateCourseCover, shuffleCover, type CourseCoverOptions, type CoverPaletteId } from '@/utils/courseCover'
import { parseOutline } from '@/utils/courseOutline'
import type { Course, Package } from '@/types'

export type NewCourseStart =
  | { type: 'blank' }
  | { type: 'outline', text: string }
  | { type: 'package', pkg: Package }
  | { type: 'tutorial', tutorialId: string }
type StartType = NewCourseStart['type']

const props = defineProps<{ kind: 'course' | 'tutorial', creating: boolean, error: string }>()
const cover = defineModel<CourseCoverOptions | null>('cover', { required: true })
const title = defineModel<string>('title', { required: true })
const description = defineModel<string>('description', { required: true })
const tags = defineModel<string>('tags', { required: true })
const emit = defineEmits<{ create: [start: NewCourseStart], cancel: [], moreCovers: [], kind: [kind: 'course' | 'tutorial'] }>()

const { t } = useI18n()
const { invoke } = useLocalApi()
const { activeIdentity, stakeAddress } = useProfiles()

const STARTS: { id: StartType, icon: string }[] = [
  { id: 'blank', icon: 'M7 3h7l5 5v13H7zM14 3v5h5M12 12v6M9 15h6' },
  { id: 'outline', icon: 'M9 6h11M9 12h11M9 18h11M4 6h.01M4 12h.01M4 18h.01' },
  { id: 'package', icon: 'M3 7l9-4 9 4v10l-9 4-9-4zM3 7l9 4 9-4M12 11v10' },
  { id: 'tutorial', icon: 'M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18zM10 8.5v7l6-3.5z' },
]
const start = ref<StartType>('blank')
const startType = computed<StartType>(() => props.kind === 'tutorial' && start.value !== 'package' ? 'blank' : start.value)
const starts = computed(() => props.kind === 'tutorial' ? STARTS.filter(s => s.id === 'blank' || s.id === 'package') : STARTS)

// From an outline
const outlineText = ref('')
const chapters = computed(() => parseOutline(outlineText.value))
const lessonCount = computed(() => chapters.value.reduce((n, c) => n + c.lessons.length, 0))

// Import a package
const pkg = ref<Package | null>(null)
const packageLessons = computed(() => pkg.value ? launchables(pkg.value.description.tree).length : 0)
function packageChosen(chosen: Package) {
  pkg.value = chosen
  if (!title.value.trim()) title.value = chosen.title
}

// From a tutorial
const tutorials = ref<Course[]>([])
const tutorialsLoaded = ref(false)
const tutorialId = ref('')
onMounted(async () => {
  const all = await invoke<Course[]>('list_courses', { status: null }).catch(() => [] as Course[])
  tutorials.value = all
    .filter(c => c.kind === 'tutorial' && c.author_address === stakeAddress.value)
    .sort((a, b) => b.updated_at.localeCompare(a.updated_at))
  tutorialId.value = tutorials.value[0]?.id ?? ''
  tutorialsLoaded.value = true
})

const ready = computed(() => {
  switch (startType.value) {
    case 'outline': return chapters.value.length > 0
    case 'package': return pkg.value !== null
    case 'tutorial': return Boolean(tutorialId.value)
    default: return true
  }
})
const createLabel = computed(() => startType.value === 'package' ? t('instructor.newCourse.importDraft') : t('instructor.compose.createDraft'))

function create() {
  if (!ready.value || props.creating) return
  const type = startType.value
  if (type === 'outline') emit('create', { type, text: outlineText.value })
  else if (type === 'package' && pkg.value) emit('create', { type, pkg: pkg.value })
  else if (type === 'tutorial') emit('create', { type, tutorialId: tutorialId.value })
  else emit('create', { type: 'blank' })
}

// The learner's card
const coverSvg = computed(() => cover.value ? generateCourseCover(cover.value) : null)
const preview = computed<Course>(() => ({
  id: 'new-course-preview',
  title: title.value.trim() || t('instructor.newCourse.untitled', { kind: t('instructor.newCourse.kind.' + props.kind) }),
  kind: props.kind,
  description: description.value.trim() || null,
  author_address: stakeAddress.value ?? '',
  author_name: activeIdentity.value?.display_name ?? null,
  author_username: activeIdentity.value?.username ?? null,
  creator_did: null,
  co_instructors: [],
  content_cid: null,
  thumbnail_cid: null,
  thumbnail_svg: coverSvg.value,
  tags: tags.value.split(',').map(tag => tag.trim()).filter(Boolean),
  skill_ids: [],
  version: 1,
  status: 'draft',
  published_at: null,
  on_chain_tx: null,
  created_at: '',
  updated_at: '',
}))
function shuffle() { if (cover.value) cover.value = shuffleCover(cover.value) }
function setPalette(id: CoverPaletteId) { if (cover.value) cover.value = { ...cover.value, palette: id } }
</script>

<template>
  <div class="nc">
    <header class="nc-head">
      <div class="min-w-0">
        <h1 class="text-2xl font-bold text-foreground sm:text-3xl">{{ kind === 'tutorial' ? $t('instructor.compose.newTutorial') : $t('instructor.compose.newCourse') }}</h1>
        <p class="mt-1 text-sm text-muted-foreground">{{ kind === 'tutorial' ? $t('instructor.compose.tutorialIntro') : $t('instructor.compose.courseIntro') }}</p>
      </div>
      <div class="flex flex-wrap items-center gap-2">
        <div class="flex rounded-lg border border-border p-0.5 text-sm" role="radiogroup" :aria-label="$t('instructor.newCourse.kindLabel')">
          <button
            v-for="k in (['course', 'tutorial'] as const)"
            :key="k"
            type="button"
            role="radio"
            :aria-checked="kind === k"
            class="min-h-9 rounded-md px-3 font-medium"
            :class="kind === k ? 'bg-primary text-primary-foreground' : 'text-muted-foreground hover:text-foreground'"
            @click="emit('kind', k)"
          >{{ $t('instructor.newCourse.kind.' + k) }}</button>
        </div>
        <span class="hidden items-center gap-2 sm:flex">
          <span class="mx-1 h-6 w-px bg-border" aria-hidden="true" />
          <AppButton type="button" variant="ghost" @click="emit('cancel')">{{ $t('common.actions.cancel') }}</AppButton>
          <AppButton type="button" :loading="creating" :disabled="!ready" data-testid="new-course-create" @click="create">{{ createLabel }}</AppButton>
        </span>
      </div>
    </header>

    <div class="nc-starts" :class="{ 'nc-starts--two': starts.length === 2 }" role="radiogroup" :aria-label="$t('instructor.newCourse.startLabel')">
      <button
        v-for="s in starts"
        :key="s.id"
        type="button"
        role="radio"
        :aria-checked="startType === s.id"
        class="nc-start pressable"
        :class="{ 'nc-start--on': startType === s.id }"
        @click="start = s.id"
      >
        <span class="nc-start__icon"><svg class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path :d="s.icon" /></svg></span>
        <span class="min-w-0">
          <strong class="block text-sm leading-5">{{ $t('instructor.newCourse.start.' + s.id) }}</strong>
          <span class="hidden text-xs leading-4 text-muted-foreground sm:block">{{ $t('instructor.newCourse.startHint.' + s.id) }}</span>
        </span>
      </button>
    </div>

    <!-- Phone: the card at a glance; the full preview is further down -->
    <div class="flex items-center gap-3 rounded-xl border border-border bg-card p-2.5 sm:hidden">
      <CourseThumb :course="{ id: preview.id, kind, thumbnail_svg: coverSvg }" class="w-28" rounded="sm" />
      <span class="min-w-0 flex-1">
        <span class="block text-[11px] font-medium uppercase tracking-wide text-muted-foreground">{{ $t('instructor.newCourse.preview') }}</span>
        <strong class="block truncate text-sm leading-5">{{ preview.title }}</strong>
        <AppButton v-if="cover" type="button" size="xs" variant="ghost" class="-ms-2 mt-0.5" @click="shuffle">{{ $t('instructor.newCourse.shuffleCover') }}</AppButton>
      </span>
    </div>

    <div class="nc-grid">
      <section class="nc-form card space-y-4 p-4 sm:p-5">
        <h2 class="text-sm font-semibold text-foreground">{{ $t('instructor.newCourse.details') }}</h2>
        <AppInput v-model="title" :label="$t('instructor.compose.titleLabel')" :placeholder="$t('instructor.compose.titlePlaceholder')" />
        <AppTextarea v-model="description" :label="$t('instructor.compose.descriptionLabel')" :rows="3" :placeholder="$t('instructor.compose.descriptionPlaceholder')" />
        <AppInput v-model="tags" :label="$t('instructor.compose.tagsLabel')" :placeholder="$t('instructor.compose.tagsPlaceholder')" />
      </section>

      <section class="nc-startpanel card space-y-3 p-4 sm:p-5" data-testid="new-course-start-panel">
        <template v-if="startType === 'blank'">
          <h2 class="text-sm font-semibold text-foreground">{{ $t('instructor.newCourse.next') }}</h2>
          <ol class="space-y-2.5">
            <li v-for="(step, i) in (['outline', 'check', 'preview', 'publish'] as const)" :key="step" class="flex items-center gap-3 text-sm">
              <span class="grid h-7 w-7 flex-none place-items-center rounded-full bg-primary/10 text-xs font-bold text-primary-text">{{ i + 1 }}</span>{{ $t('instructor.newCourse.step.' + step) }}
            </li>
          </ol>
        </template>

        <template v-else-if="startType === 'outline'">
          <div class="flex flex-wrap items-baseline justify-between gap-2">
            <h2 class="text-sm font-semibold text-foreground">{{ $t('instructor.newCourse.outlineTitle') }}</h2>
            <span class="text-xs text-muted-foreground">{{ $t('instructor.newCourse.outlineSyntax') }}</span>
          </div>
          <textarea
            v-model="outlineText"
            rows="8"
            :aria-label="$t('instructor.newCourse.outlineTitle')"
            :placeholder="$t('instructor.newCourse.outlinePlaceholder')"
            spellcheck="false"
            class="w-full rounded-lg border border-border bg-muted p-3 font-mono text-xs leading-5 text-foreground placeholder:text-muted-foreground focus:border-primary focus:outline-none"
          />
          <p class="text-xs font-medium" :class="chapters.length ? 'text-primary' : 'text-muted-foreground'" role="status">
            {{ $t('instructor.newCourse.outlineFound', { chapters: $t('instructor.newCourse.chapters', { count: chapters.length }, chapters.length), lessons: $t('instructor.newCourse.lessons', { count: lessonCount }, lessonCount) }) }}
          </p>
          <ul v-if="chapters.length" class="space-y-1.5 text-sm">
            <li v-for="(c, i) in chapters" :key="i" class="rounded-lg bg-muted/60 px-3 py-2">
              <strong class="block truncate text-sm">{{ i + 1 }}. {{ c.title || $t('instructor.newCourse.untitledChapter') }}</strong>
              <span v-if="c.lessons.length" class="block truncate text-xs leading-5 text-muted-foreground">{{ c.lessons.join(' · ') }}</span>
            </li>
          </ul>
        </template>

        <template v-else-if="startType === 'package'">
          <h2 class="text-sm font-semibold text-foreground">{{ $t('instructor.newCourse.packageTitle') }}</h2>
          <div v-if="pkg" class="space-y-3" data-testid="new-course-package">
            <div class="flex items-center gap-3 rounded-lg border border-border bg-muted/50 p-3">
              <span class="grid h-10 w-10 flex-none place-items-center rounded-lg bg-primary/10 text-primary"><svg class="h-5 w-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><path d="M3 7l9-4 9 4v10l-9 4-9-4zM3 7l9 4 9-4M12 11v10" /></svg></span>
              <span class="min-w-0 flex-1">
                <strong class="block truncate text-sm leading-5">{{ pkg.title }}</strong>
                <span class="block text-xs leading-5 text-muted-foreground">{{ $t(`instructor.package.standards.${pkg.standard}`) }} · {{ $t('instructor.newCourse.lessons', { count: packageLessons }, packageLessons) }}</span>
              </span>
              <AppButton type="button" size="xs" variant="ghost" @click="pkg = null">{{ $t('instructor.newCourse.replace') }}</AppButton>
            </div>
            <p class="text-xs text-muted-foreground">{{ $t('instructor.newCourse.packageNote') }}</p>
          </div>
          <PackagePicker v-else :will-be-public="true" purpose="add" @confirm="packageChosen" @cancel="start = 'blank'" />
        </template>

        <template v-else>
          <h2 class="text-sm font-semibold text-foreground">{{ $t('instructor.newCourse.tutorialTitle') }}</h2>
          <p v-if="tutorialsLoaded && !tutorials.length" class="rounded-lg border border-dashed border-border px-3 py-4 text-center text-sm text-muted-foreground">{{ $t('instructor.newCourse.noTutorials') }}</p>
          <div v-else class="space-y-2" role="radiogroup" :aria-label="$t('instructor.newCourse.tutorialTitle')">
            <button
              v-for="tut in tutorials"
              :key="tut.id"
              type="button"
              role="radio"
              :aria-checked="tutorialId === tut.id"
              class="flex w-full min-w-0 items-center gap-3 rounded-lg border p-2 text-start"
              :class="tutorialId === tut.id ? 'border-primary bg-primary/5' : 'border-border hover:border-primary/50'"
              @click="tutorialId = tut.id"
            >
              <CourseThumb :course="tut" class="w-24" rounded="sm" />
              <span class="min-w-0 flex-1">
                <strong class="block truncate text-sm leading-5">{{ tut.title }}</strong>
                <span class="block text-xs leading-5 text-muted-foreground">{{ $t('instructor.newCourse.tutorialStatus.' + (tut.status === 'published' ? 'published' : 'draft')) }}</span>
              </span>
              <span class="grid h-5 w-5 flex-none place-items-center rounded-full border-2" :class="tutorialId === tut.id ? 'border-primary' : 'border-border'" aria-hidden="true">
                <span v-if="tutorialId === tut.id" class="h-2.5 w-2.5 rounded-full bg-primary" />
              </span>
            </button>
          </div>
          <p class="text-xs text-muted-foreground">{{ $t('instructor.newCourse.tutorialNote') }}</p>
        </template>
      </section>

      <aside class="nc-preview space-y-3" :aria-label="$t('instructor.newCourse.preview')">
        <div class="flex flex-wrap items-baseline justify-between gap-2">
          <h2 class="text-sm font-semibold text-foreground">{{ $t('instructor.newCourse.preview') }}</h2>
          <span class="text-xs text-muted-foreground">{{ $t('instructor.newCourse.previewHint') }}</span>
        </div>
        <div class="nc-card" inert data-testid="new-course-preview"><CourseCard :key="coverSvg ?? 'none'" :course="preview" /></div>
        <div class="card space-y-3 p-3">
          <div class="flex flex-wrap items-center justify-between gap-2">
            <span class="text-sm font-medium">{{ $t('instructor.cover.title') }}</span>
            <div class="flex gap-1">
              <AppButton v-if="cover" type="button" size="xs" variant="ghost" @click="shuffle">{{ $t('instructor.newCourse.shuffle') }}</AppButton>
              <AppButton type="button" size="xs" variant="ghost" data-cover-open @click="emit('moreCovers')">{{ $t('instructor.newCourse.morePictures') }}</AppButton>
            </div>
          </div>
          <div v-if="cover" class="flex flex-wrap gap-1.5" role="radiogroup" :aria-label="$t('instructor.newCourse.coverColour')">
            <button
              v-for="id in COVER_PALETTE_IDS"
              :key="id"
              type="button"
              role="radio"
              :aria-checked="cover.palette === id"
              :aria-label="$t('instructor.newCourse.colour', { n: COVER_PALETTE_IDS.indexOf(id) + 1 })"
              class="nc-swatch"
              :class="{ 'nc-swatch--on': cover.palette === id }"
              :style="{ '--bg': COVER_PALETTES[id].background, '--ac': COVER_PALETTES[id].accent }"
              @click="setPalette(id)"
            />
          </div>
        </div>
      </aside>
    </div>

    <p v-if="error" role="alert" class="text-sm text-error">{{ error }}</p>
    <footer class="nc-foot">
      <AppButton type="button" variant="ghost" @click="emit('cancel')">{{ $t('common.actions.cancel') }}</AppButton>
      <AppButton type="button" :loading="creating" :disabled="!ready" @click="create">{{ createLabel }}</AppButton>
    </footer>
  </div>
</template>

<style scoped>
.nc { display: grid; gap: 1.25rem; min-width: 0; }
.nc-head { display: flex; flex-wrap: wrap; align-items: flex-end; justify-content: space-between; gap: .75rem; }
.nc-starts { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: .5rem; }
@media (min-width: 640px) {
  .nc-starts { grid-template-columns: repeat(4, minmax(0, 1fr)); gap: .75rem; }
  .nc-starts--two { grid-template-columns: repeat(2, minmax(0, 1fr)); }
}
.nc-start {
  display: flex; align-items: center; gap: .625rem; min-width: 0; padding: .625rem .75rem; text-align: start;
  border: 1px solid var(--app-border); border-radius: var(--radius-lg); background: var(--app-card);
}
.nc-start--on {
  border-color: var(--app-primary);
  box-shadow: 0 0 0 1px var(--app-primary);
  background: color-mix(in srgb, var(--app-primary) 7%, var(--app-card));
}
.nc-start__icon {
  display: grid; place-items: center; flex: none; width: 2.25rem; height: 2.25rem; border-radius: var(--radius);
  background: color-mix(in srgb, var(--app-primary) 12%, transparent); color: var(--app-primary-ink);
}
.nc-grid { display: grid; gap: 1rem; grid-template-columns: minmax(0, 1fr); grid-template-areas: "form" "start" "preview"; align-items: start; }
.nc-form { grid-area: form; }
.nc-startpanel { grid-area: start; }
.nc-preview { grid-area: preview; }
@media (min-width: 1024px) {
  .nc-grid { grid-template-columns: minmax(0, 1fr) 20rem; grid-template-areas: "form preview" "start preview"; }
  .nc-preview { position: sticky; top: 1rem; }
}
@media (min-width: 1536px) {
  .nc-grid { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) 21rem; grid-template-areas: "form start preview"; }
}
.nc-card :deep(.cc-grid) { pointer-events: none; }
.nc-swatch {
  width: 1.75rem; height: 1.75rem; border-radius: 9999px;
  background: radial-gradient(circle at 70% 30%, var(--ac) 0 28%, transparent 30%), var(--bg);
  box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--app-foreground) 15%, transparent);
}
.nc-swatch--on { box-shadow: 0 0 0 2px var(--app-card), 0 0 0 4px var(--app-primary); }
.nc-foot { display: flex; justify-content: flex-end; gap: .5rem; padding-top: 1rem; border-top: 1px solid var(--app-border); }
@media (min-width: 640px) { .nc-foot { display: none; } }
</style>

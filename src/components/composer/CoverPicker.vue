<script setup lang="ts">
// Draws a cover in the style of the example courses. The creator shuffles,
// or picks a picture and a colour, and sees the result at once; nothing is
// saved until "Use this cover". Controls are native radios and a checkbox, so
// arrow keys move within a group and Tab moves between groups.
import { computed, ref, useId } from 'vue'
import { useI18n } from 'vue-i18n'
import { AppButton } from '@/components/ui'
import {
  COVER_MOTIFS,
  COVER_PALETTE_IDS,
  COVER_PALETTES,
  generateCourseCover,
  shuffleCover,
  type CourseCoverOptions,
} from '@/utils/courseCover'
import { sanitizeSvg } from '@/utils/sanitize'

interface Props {
  /** Where the picker starts. */
  initial: CourseCoverOptions
  /** The course already has a drawn cover, so it can be removed. */
  hasCover?: boolean
  saving?: boolean
}

const props = withDefaults(defineProps<Props>(), { hasCover: false, saving: false })
const emit = defineEmits<{ use: [options: CourseCoverOptions], remove: [], cancel: [] }>()
const { t } = useI18n()
const id = useId()

const options = ref<CourseCoverOptions>({ ...props.initial, play: props.initial.play === true })
const preview = computed(() => sanitizeSvg(generateCourseCover(options.value)))
const motifs = computed(() => COVER_MOTIFS.map(motif => ({
  motif,
  label: t(`instructor.cover.motifs.${motif}`),
  svg: sanitizeSvg(generateCourseCover({ ...options.value, motif })),
})))
const palettes = COVER_PALETTE_IDS.map(palette => ({ palette, ...COVER_PALETTES[palette] }))
const description = computed(() => t('instructor.cover.previewLabel', {
  picture: t(`instructor.cover.motifs.${options.value.motif}`),
  colour: t(`instructor.cover.palettes.${options.value.palette}`),
}))

function shuffle() { options.value = shuffleCover(options.value) }
</script>

<template>
  <div class="cover-picker" data-cover-picker>
    <p class="cover-picker__help text-sm text-muted-foreground">{{ t('instructor.cover.help') }}</p>

    <div class="cover-picker__main">
    <div class="cover-picker__preview" role="img" :aria-label="description" data-cover-preview v-html="preview" />

    <div class="flex flex-wrap items-center gap-3">
      <AppButton type="button" variant="secondary" class="cover-picker__target" data-cover-shuffle @click="shuffle">
        <svg class="h-4 w-4" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2" aria-hidden="true">
          <path stroke-linecap="round" stroke-linejoin="round" d="M16 3h5v5M4 20 21 3M21 16v5h-5M15 15l6 6M4 4l5 5" />
        </svg>
        {{ t('instructor.cover.shuffle') }}
      </AppButton>
      <label class="cover-picker__target flex items-center gap-2 text-sm">
        <input v-model="options.play" type="checkbox" class="h-4 w-4 accent-primary" data-cover-play>
        {{ t('instructor.cover.play') }}
      </label>
    </div>

    <fieldset class="space-y-2">
      <legend class="mb-2 text-sm font-medium">{{ t('instructor.cover.colour') }}</legend>
      <div class="cover-picker__swatches flex flex-wrap gap-2">
        <label
          v-for="item in palettes"
          :key="item.palette"
          class="cover-picker__swatch"
          :title="t(`instructor.cover.palettes.${item.palette}`)"
          :style="{ '--swatch-bg': item.background, '--swatch-accent': item.accent }"
          :data-cover-palette="item.palette"
        >
          <input v-model="options.palette" type="radio" class="sr-only" :name="`${id}-palette`" :value="item.palette">
          <span class="sr-only">{{ t(`instructor.cover.palettes.${item.palette}`) }}</span>
          <span class="cover-picker__swatch-fill" aria-hidden="true" />
        </label>
      </div>
    </fieldset>
    </div>

    <fieldset class="cover-picker__pictures">
      <legend class="mb-2 text-sm font-medium">{{ t('instructor.cover.picture') }}</legend>
      <div class="cover-picker__motifs">
        <label v-for="item in motifs" :key="item.motif" class="cover-picker__motif" :title="item.label" :data-cover-motif="item.motif">
          <input v-model="options.motif" type="radio" class="sr-only" :name="`${id}-motif`" :value="item.motif">
          <span class="sr-only">{{ item.label }}</span>
          <span class="cover-picker__motif-art" aria-hidden="true" v-html="item.svg" />
        </label>
      </div>
    </fieldset>

    <div class="cover-picker__actions">
      <AppButton v-if="hasCover" type="button" variant="ghost" class="cover-picker__target" :disabled="saving" data-cover-remove @click="emit('remove')">
        {{ t('instructor.cover.remove') }}
      </AppButton>
      <span class="flex-1" />
      <AppButton type="button" variant="ghost" class="cover-picker__target" :disabled="saving" @click="emit('cancel')">
        {{ t('common.actions.cancel') }}
      </AppButton>
      <AppButton type="button" class="cover-picker__target" :loading="saving" data-cover-use @click="emit('use', { ...options })">
        {{ t('instructor.cover.use') }}
      </AppButton>
    </div>
  </div>
</template>

<style scoped>
.cover-picker { display: grid; gap: 1rem; min-width: 0; }
.cover-picker__main { display: grid; gap: 1rem; align-content: start; min-width: 0; }
/* Room for the selection ring, which sits outside each choice. */
.cover-picker__swatches, .cover-picker__motifs { padding: 4px; }
/* Wide screens keep the preview beside the pictures, so it never scrolls away. */
@media (min-width: 900px) {
  .cover-picker {
    grid-template-columns: minmax(0, 1.15fr) minmax(0, 1fr);
    grid-template-areas: "help help" "main pictures" "actions actions";
    column-gap: 1.5rem;
  }
  .cover-picker__help { grid-area: help; }
  .cover-picker__main { grid-area: main; }
  .cover-picker__pictures { grid-area: pictures; }
  .cover-picker__actions { grid-area: actions; }
}
.cover-picker__preview {
  aspect-ratio: 16 / 9;
  width: 100%;
  overflow: hidden;
  border-radius: var(--radius-lg);
  border: 1px solid var(--app-border);
}
.cover-picker__preview :deep(svg),
.cover-picker__motif-art :deep(svg) { display: block; width: 100%; height: 100%; }

.cover-picker__target { min-height: 44px; }

.cover-picker__swatch {
  position: relative;
  display: grid;
  place-items: center;
  width: 44px;
  height: 44px;
  border-radius: 9999px;
  cursor: pointer;
}
.cover-picker__swatch-fill {
  width: 34px;
  height: 34px;
  border-radius: 9999px;
  background: radial-gradient(circle at 70% 30%, var(--swatch-accent) 0 28%, transparent 30%), var(--swatch-bg);
  box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--app-foreground) 15%, transparent);
  transition: box-shadow var(--transition-fast);
}
.cover-picker__swatch:has(input:checked) .cover-picker__swatch-fill {
  box-shadow: 0 0 0 2px var(--app-card), 0 0 0 4px var(--app-primary);
}
.cover-picker__swatch:has(input:focus-visible),
.cover-picker__motif:has(input:focus-visible) { outline: 2px solid var(--app-ring); outline-offset: 2px; }

.cover-picker__motifs {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 0.5rem;
}
@media (min-width: 640px) and (max-width: 899px) {
  .cover-picker__motifs { grid-template-columns: repeat(5, minmax(0, 1fr)); }
}
.cover-picker__motif {
  position: relative;
  display: block;
  min-height: 44px;
  border-radius: var(--radius);
  cursor: pointer;
}
.cover-picker__motif-art {
  display: block;
  aspect-ratio: 16 / 9;
  overflow: hidden;
  border-radius: var(--radius);
  box-shadow: 0 0 0 1px var(--app-border);
  transition: box-shadow var(--transition-fast);
  pointer-events: none;
}
.cover-picker__motif:has(input:checked) .cover-picker__motif-art {
  box-shadow: 0 0 0 2px var(--app-card), 0 0 0 4px var(--app-primary);
}

.cover-picker__actions { display: flex; flex-wrap: wrap; align-items: center; gap: 0.5rem; }
</style>

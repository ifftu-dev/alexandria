<script setup lang="ts">
// A course's cover at any size: its drawn cover, its image cover, or, when it
// has neither, the starting cover generated from its id in the same style.
import { computed } from 'vue'
import { fallbackCourseCover } from '@/utils/courseCover'
import { sanitizeSvg } from '@/utils/sanitize'
import { useCoverImage } from '@/composables/useCoverImage'

export interface ThumbCourse {
  id: string
  kind?: string | null
  thumbnail_svg?: string | null
  thumbnail_cid?: string | null
}

const props = withDefaults(defineProps<{
  course: ThumbCourse
  rounded?: 'sm' | 'md' | 'lg' | 'none'
}>(), { rounded: 'md' })

const image = useCoverImage(computed(() => props.course.thumbnail_svg ? null : props.course.thumbnail_cid?.trim() || null))
const svg = computed(() => props.course.thumbnail_svg
  ? sanitizeSvg(props.course.thumbnail_svg)
  : image.value ? '' : sanitizeSvg(fallbackCourseCover(props.course)))
</script>

<template>
  <div class="course-thumb" :class="`course-thumb--${rounded}`" aria-hidden="true">
    <img v-if="!svg && image" :src="image" alt="">
    <div v-else class="course-thumb__art" v-html="svg" />
  </div>
</template>

<style scoped>
.course-thumb {
  aspect-ratio: 16 / 9;
  overflow: hidden;
  flex: none;
  background: var(--app-muted);
  box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--app-foreground) 8%, transparent);
}
.course-thumb__art,
.course-thumb img { display: block; width: 100%; height: 100%; object-fit: cover; }
.course-thumb__art :deep(svg) { display: block; width: 100%; height: 100%; }
.course-thumb--sm { border-radius: 6px; }
.course-thumb--md { border-radius: var(--radius); }
.course-thumb--lg { border-radius: var(--radius-lg); }
.course-thumb--none { border-radius: 0; box-shadow: none; }
</style>

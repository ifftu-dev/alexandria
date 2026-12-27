<script setup lang="ts">
import { ref, computed, onMounted } from 'vue'
import { useLocalApi } from "@/composables/useLocalApi"
import type { Course } from '@/types'
import { sanitizeSvg } from '@/utils/sanitize'
import { fallbackCourseCover } from '@/utils/courseCover'
import { ProvenanceBadge } from '@/components/ui'
import CourseTeachingByline from './CourseTeachingByline.vue'
import { useCourseTimings } from '@/composables/useCourseTimings'
import { lengthKind } from '@/utils/courseLength'
import CoverOverlays from './CoverOverlays.vue'
import CourseProgressLine from './CourseProgressLine.vue'

const { invoke } = useLocalApi()

interface Props {
  course: Course
  /** 'grid' for the standard vertical card, 'compact' for a small horizontal card */
  variant?: 'grid' | 'compact'
}

const props = withDefaults(defineProps<Props>(), {
  variant: 'grid',
})

// Module-level cache: CID → blob URL (shared across all CourseCard instances)
const cidCache = new Map<string, string>()

const thumbnailUrl = ref<string | null>(null)

const { timingFor, ensureLoaded } = useCourseTimings()
const timing = computed(() => timingFor(props.course.id))
const kind = computed(() => lengthKind(props.course.kind))

onMounted(async () => {
  void ensureLoaded()
  const cid = props.course.thumbnail_cid
  if (props.course.thumbnail_svg || !cid) return

  // Check cache first
  const cached = cidCache.get(cid)
  if (cached) {
    thumbnailUrl.value = cached
    return
  }

  try {
    const bytes = await invoke<number[]>('content_resolve_bytes', { identifier: cid })
    const blob = new Blob([new Uint8Array(bytes)], { type: 'image/png' })
    const url = URL.createObjectURL(blob)
    cidCache.set(cid, url)
    thumbnailUrl.value = url
  } catch {
    // No image: the generated cover stays
  }
})
</script>

<template>
  <article class="cc-grid pressable group" v-if="variant === 'grid'">
    <!-- Thumbnail -->
    <div class="cc-thumb">
      <div v-if="course.thumbnail_svg" class="cc-thumb__img" v-html="sanitizeSvg(course.thumbnail_svg)" />
      <div v-else-if="thumbnailUrl" class="cc-thumb__img">
        <img :src="thumbnailUrl" alt="" />
      </div>
      <div v-else class="cc-thumb__img" v-html="sanitizeSvg(fallbackCourseCover(course))" />

      <CoverOverlays :kind="kind" :timing="timing" />
    </div>

    <!-- Body -->
    <div class="cc-body">
      <!-- Tags -->
      <div v-if="course.tags?.length" class="cc-tags">
        <span
          v-for="tag in course.tags.slice(0, 3)"
          :key="tag"
          class="cc-tag"
        >{{ tag }}</span>
        <span v-if="course.tags.length > 3" class="cc-tag cc-tag--overflow">
          +{{ course.tags.length - 3 }}
        </span>
      </div>

      <!-- Title -->
      <h3 class="cc-title"><router-link :to="course.kind === 'tutorial' ? `/learn/${course.id}` : `/courses/${course.id}`" class="course-card-link">{{ course.title }}</router-link></h3>
      <CourseProgressLine class="cc-progress" :kind="kind" :timing="timing" />

      <!-- Description -->
      <p v-if="course.description" class="cc-desc">{{ course.description }}</p>

      <!-- Spacer to push author down -->
      <div class="flex-1" />

      <div class="cc-author">
        <CourseTeachingByline :course="course" />
        <ProvenanceBadge :provenance="course.provenance" class="cc-author__badge" />
      </div>
    </div>
  </article>
</template>

<style scoped>
/* ============================
   CourseCard — "grid" variant
   Borderless card with shadow, hover lift,
   glassmorphism stats, uppercase tags
   ============================ */

.cc-grid {
  position: relative;
  display: flex;
  flex-direction: column;
  border-radius: 0.75rem;
  background: var(--app-card);
  box-shadow: 0 1px 3px rgb(0 0 0 / 0.04), 0 4px 12px rgb(0 0 0 / 0.03);
  overflow: hidden;
  --press-scale: 0.985;
  cursor: pointer;
  text-decoration: none;
  color: inherit;
  height: 100%;
}

/* WebKit drops :active when a press lands on a clipped (truncated) child.
   These parts hold no controls, so a press on them reaches the card. */
.cc-thumb, .cc-tags, .cc-progress, .cc-desc { pointer-events: none; }

@media (hover: hover) {
  .cc-grid:hover {
    transform: translateY(-3px);
    box-shadow:
      0 8px 25px rgb(0 0 0 / 0.08),
      0 2px 10px rgb(0 0 0 / 0.04),
      0 0 0 1px color-mix(in srgb, var(--app-primary) 8%, transparent);
  }
}

:is(.dark *) .cc-grid {
  box-shadow: 0 1px 3px rgb(0 0 0 / 0.3), 0 4px 12px rgb(0 0 0 / 0.2);
}

@media (hover: hover) {
  :is(.dark *) .cc-grid:hover {
    box-shadow:
      0 8px 25px rgb(0 0 0 / 0.4),
      0 2px 10px rgb(0 0 0 / 0.3),
      0 0 0 1px color-mix(in srgb, var(--app-primary) 12%, transparent);
  }
}

/* Thumbnail */
.cc-thumb {
  position: relative;
  aspect-ratio: 16 / 9;
  overflow: hidden;
  background: var(--app-muted);
}

.cc-thumb__img {
  width: 100%;
  height: 100%;
  transition: transform var(--duration-slow) ease;
}

.cc-thumb__img :deep(svg),
.cc-thumb__img :deep(img) {
  width: 100%;
  height: 100%;
  object-fit: cover;
}

@media (hover: hover) {
  .cc-grid:hover .cc-thumb__img {
    transform: scale(1.04);
  }
}

/* Body */
.cc-body {
  display: flex;
  flex-direction: column;
  padding: 0.875rem 1rem 1rem;
  flex: 1;
}

/* Tags */
.cc-tags {
  display: flex;
  flex-wrap: nowrap;
  overflow: clip;
  gap: 0.375rem;
  margin-bottom: 0.5rem;
}

.cc-tag {
  display: inline-block;
  font-size: 0.625rem;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.06em;
  color: var(--app-primary-ink);
  background: color-mix(in srgb, var(--app-primary) 7%, transparent);
  padding: 0.125rem 0.375rem;
  border-radius: 0.25rem;
  white-space: nowrap;
  max-width: 10rem;
  overflow: hidden;
  text-overflow: ellipsis;
}

.cc-tag--overflow {
  color: var(--app-muted-foreground);
  background: var(--app-muted);
}

/* Title */
.cc-title {
  font-size: 0.9375rem;
  font-weight: 700;
  letter-spacing: -0.01em;
  line-height: 1.35;
  color: var(--app-foreground);
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
  min-height: 2.6em;
  transition: color var(--transition-fast);
}

@media (hover: hover) {
  .cc-grid:hover .cc-title {
    color: var(--app-primary-ink);
  }
}

.cc-progress {
  margin-top: 0.25rem;
}

/* Description */
.cc-desc {
  font-size: 0.8125rem;
  line-height: 1.5;
  color: var(--app-muted-foreground);
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
  margin-top: 0.25rem;
  min-height: 2.5em;
}

/* Author */
.cc-author {
  display: flex;
  align-items: center;
  gap: 0.5rem;
  margin-top: 0.75rem;
  padding-top: 0.625rem;
  border-top: 1px solid color-mix(in srgb, var(--app-border) 40%, transparent);
}

.cc-author__badge {
  margin-left: auto;
  flex-shrink: 0;
}
.course-card-link::after {
  content: '';
  position: absolute;
  inset: 0;
}
.course-card-link:focus-visible::after {
  outline: 2px solid var(--app-primary);
  outline-offset: -2px;
}
</style>

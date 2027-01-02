<script setup lang="ts">
// The title of a credited work, as a link when there is somewhere to go.
import type { LessonSource } from '@/types'
defineProps<{ source: LessonSource; title: string }>()
</script>
<template>
  <a v-if="source.url" :href="source.url" target="_blank" rel="noopener noreferrer" class="text-primary-text hover:underline">{{ title }}</a>
  <router-link v-else-if="source.ref" :to="{ path: `/courses/${source.ref.course_id}`, query: { overview: '1' } }" class="text-primary-text hover:underline">{{ title }}</router-link>
  <template v-else>{{ title }}</template>
</template>

<script setup lang="ts">
import { computed, ref, useId } from 'vue'
import PersonByline from '@/components/ui/PersonByline.vue'
import { useBylines } from '@/composables/useBylines'
import type { Course } from '@/types'
import { courseLead, teachingProfilePath } from '@/utils/byline'

const props = defineProps<{
  course: Pick<Course, 'creator_did' | 'author_name' | 'author_username' | 'co_instructors' | 'status'>
}>()

const { byline, ariaLabel } = useBylines()
const lead = computed(() => courseLead(props.course))
const additional = computed(() => props.course.co_instructors ?? [])
const teamLabel = computed(() =>
  ariaLabel(byline(additional.value, 'instructor', false).full, 'instructor'),
)
const expanded = ref(false)
const listId = useId()

function link(did: string | null | undefined) {
  return props.course.status === 'published' && did ? teachingProfilePath(did) : undefined
}
</script>

<template>
  <div class="min-w-0" data-testid="course-teaching-byline">
    <div class="flex min-w-0 items-center gap-2">
      <component :is="link(lead.did) ? 'RouterLink' : 'span'" :to="link(lead.did)" class="inline-flex min-w-0 hover:underline" :class="{ 'relative z-[1]': link(lead.did) }">
        <PersonByline :lead="lead" teaching />
      </component>
      <button
        v-if="additional.length"
        type="button"
        class="relative z-[1] shrink-0 rounded-full bg-muted px-2 py-1 text-xs text-muted-foreground hover:text-foreground"
        :aria-expanded="expanded"
        :aria-controls="listId"
        :aria-label="teamLabel"
        :title="teamLabel"
        @click="expanded = !expanded"
      >
        +{{ additional.length }}
      </button>
    </div>
    <ul v-show="expanded" :id="listId" class="mt-1 space-y-1">
      <li v-for="(person, index) in additional" :key="person.did ?? index" class="flex min-w-0">
        <component :is="link(person.did) ? 'RouterLink' : 'span'" :to="link(person.did)" class="inline-flex min-w-0 hover:underline" :class="{ 'relative z-[1]': link(person.did) }">
          <PersonByline :lead="person" teaching />
        </component>
      </li>
    </ul>
  </div>
</template>

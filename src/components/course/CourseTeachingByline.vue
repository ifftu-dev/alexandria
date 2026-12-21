<script setup lang="ts">
import { computed, ref, useId, watch } from 'vue'
import PersonByline from '@/components/ui/PersonByline.vue'
import { useBylines } from '@/composables/useBylines'
import { useI18n } from 'vue-i18n'
import { useProfiles } from '@/composables/useProfiles'
import { useStaffNames } from '@/composables/useStaffNames'
import type { Course } from '@/types'
import { courseLead, teachingProfilePath } from '@/utils/byline'

const props = defineProps<{
  course: Pick<Course, 'creator_did' | 'author_name' | 'author_username' | 'co_instructors' | 'author_address' | 'provenance'>
}>()

const { byline, ariaLabel } = useBylines()
const { t } = useI18n()
const { activeProfileId, stakeAddress } = useProfiles()
const { ensureOwnDid, ownDid, isSelf } = useStaffNames()
watch(activeProfileId, id => { if (id) void ensureOwnDid() }, { immediate: true })

const lead = computed(() => {
  const person = courseLead(props.course)
  if (person.did) return person
  if (props.course.author_address === stakeAddress.value) return { ...person, did: ownDid.value }
  const example = props.course.provenance === 'ai_generated'
    ? /^dev-seed-person-([a-z]+)$/.exec(props.course.author_address)
    : null
  return example
    ? { ...person, did: `did:example:alexandria-dev-seed-${example[1]}` }
    : person
})
const additional = computed(() => props.course.co_instructors ?? [])
const teamLabel = computed(() =>
  ariaLabel(byline(additional.value.map(person => isSelf(person.did)
    ? { display_name: t('instructor.workspace.you') }
    : person), 'instructor', false).full, 'instructor'),
)
const expanded = ref(false)
const listId = useId()

function link(did: string | null | undefined) {
  return isSelf(did) ? '/profile' : did ? teachingProfilePath(did) : undefined
}
</script>

<template>
  <div class="min-w-0" data-testid="course-teaching-byline">
    <div class="flex min-w-0 items-center gap-2">
      <PersonByline :lead="lead" :teaching-to="link(lead.did)" :self="isSelf(lead.did)" teaching />
      <button
        v-if="additional.length"
        type="button"
        class="relative z-[1] shrink-0 rounded-full bg-muted px-2 py-1 text-xs text-muted-foreground hover:text-foreground"
        :aria-expanded="expanded"
        :aria-controls="listId"
        :aria-label="teamLabel"
        :title="teamLabel"
        @click.stop="expanded = !expanded"
      >
        +{{ additional.length }}
      </button>
    </div>
    <ul v-show="expanded" :id="listId" class="mt-1 space-y-1">
      <li v-for="(person, index) in additional" :key="person.did ?? index" class="flex min-w-0">
        <PersonByline :lead="person" :teaching-to="link(person.did)" :self="isSelf(person.did)" teaching />
      </li>
    </ul>
  </div>
</template>

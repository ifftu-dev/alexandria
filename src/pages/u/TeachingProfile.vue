<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { usePhoneTopBar } from '@/composables/usePhoneTopBar'
import { AppAlert, AppSpinner, EmptyState } from '@/components/ui'
import ProfileHeader from '@/components/profile/ProfileHeader.vue'
import { useLocalApi } from '@/composables/useLocalApi'
import { useProfiles } from '@/composables/useProfiles'
import type { PersonRef, PublicProfile } from '@/types'

const route = useRoute()
const router = useRouter()
const { invoke } = useLocalApi()
const { activeProfileId } = useProfiles()

function goBack() {
  if (router.options.history.state.back) router.back()
  else void router.push({ name: 'courses' })
}
usePhoneTopBar(() => ({ back: goBack }))

const did = computed(() => String(route.params.id ?? ''))
interface TeachingCourse {
  course_id: string
  title: string
  kind: string
  instructor: PersonRef
}

const courses = ref<TeachingCourse[]>([])
const loading = ref(true)
const error = ref<string | null>(null)

const profile = computed<PublicProfile | null>(() => {
  if (!courses.value.length) return null
  const person = courses.value.find(({ instructor }) => instructor.display_name || instructor.username)?.instructor
  return {
    did: did.value,
    display_name: person?.display_name ?? null,
    username: person?.username ?? null,
    bio: null,
    avatar_cid: null,
  }
})

watch([did, activeProfileId], async ([instructor], _, onCleanup) => {
  let current = true
  onCleanup(() => { current = false })
  courses.value = []
  error.value = null
  loading.value = true
  try {
    const result = await invoke<TeachingCourse[]>('list_instructor_courses', { did: instructor })
    if (current) courses.value = result
  } catch (cause) {
    if (current) error.value = String(cause)
  } finally {
    if (current) loading.value = false
  }
}, { immediate: true })
</script>

<template>
  <div class="space-y-6">
    <button type="button" class="page-back text-xs text-muted-foreground hover:text-foreground" @click="goBack">
      ‹ {{ $t('common.actions.back') }}
    </button>
    <AppSpinner v-if="loading" size="lg" :label="$t('profile.fetching')" />
    <AppAlert v-else-if="error" variant="error" role="alert">{{ $t('profile.error.couldntLoad', { error }) }}</AppAlert>
    <template v-else-if="profile">
      <ProfileHeader :profile="profile" />
      <section class="space-y-3">
        <h2 class="text-base font-semibold">{{ $t('profile.teaches.title') }}</h2>
        <ul class="grid gap-3 sm:grid-cols-2">
          <li v-for="course in courses" :key="course.course_id">
            <RouterLink
              :to="course.kind === 'tutorial' ? `/learn/${course.course_id}` : `/courses/${course.course_id}`"
              class="block h-full rounded-xl border border-border bg-card p-4 font-semibold hover:underline"
            >
              {{ course.title }}
            </RouterLink>
          </li>
        </ul>
      </section>
    </template>
    <EmptyState v-else illustration="books" :title="$t('instructor.dashboard.preferences.noPublishedTitle')" />
  </div>
</template>

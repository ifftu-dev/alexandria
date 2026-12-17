<script setup lang="ts">
import { computed, ref } from 'vue'
import { useAccountStatus } from '@/composables/useAccountStatus'
import { AppButton, AppModal } from '@/components/ui'

const props = defineProps<{ teaching?: boolean }>()
const { status } = useAccountStatus()
const open = ref(false)
const actions = computed(() => {
  const account = status.value
  if (!account || account.activation_state !== 'active' || account.reopen_after_activation) return []
  const post = { label: 'opinions.threads.create', to: '/discussions/new', icon: 'M4 5h16v12H9l-5 4z M8 9h8m-8 4h5' }
  if (props.teaching) {
    if (!account.roles.includes('instructor')) return []
    return [
      { label: 'instructor.compose.newTutorial', to: '/instructor/composer/new?kind=tutorial', icon: 'M3 5h18v14H3z M10 9l5 3-5 3z' },
      { label: 'instructor.compose.newCourse', to: '/instructor/composer/new?kind=course', icon: 'M3 4q5-2 9 1 4-3 9-1v15q-5-2-9 1-4-3-9-1z M12 5v15' },
      { label: 'classrooms.actions.createClassroom', to: '/classrooms?action=create', icon: 'M3 4h18v13H3z M8 21h8m-4-4v4 M9 10h6m-3-3v6' },
      { label: 'dashboard.quick.plan', to: '/tutoring?action=plan', icon: 'M3 5h18v16H3z M3 10h18M7 3v4m10-4v4 M8 15h3' },
      post,
      { label: 'dashboard.quick.proposal', to: '/discussions/new?template=proposal', icon: 'M3 9l9-6 9 6z M6 12v6m6-6v6m6-6v6 M3 21h18' },
      { label: 'tutoring.create.title', to: '/tutoring?action=host', icon: 'M3 6h12v12H3z M15 10l6-4v12l-6-4z' },
    ]
  }
  return [
    { label: 'goals.index.addGoal', to: '/goals?add=1', icon: 'M12 3a9 9 0 1 0 9 9 M12 8a4 4 0 1 0 4 4 M12 12l9-9m-5 0h5v5' },
    { label: 'dashboard.home.hero.exploreCta', to: '/courses', icon: 'M10 3a7 7 0 1 0 0 14 7 7 0 1 0 0-14 M15 15l6 6' },
    { label: 'tutoring.join.title', to: '/tutoring?action=join', icon: 'M3 6h12v12H3z M15 10l6-4v12l-6-4z' },
    post,
  ]
})
</script>

<template>
  <template v-if="actions.length">
    <AppButton aria-haspopup="dialog" class="min-h-11" size="sm" data-testid="quick-actions" @click="open = true">
      <svg class="size-4" aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"><path d="M12 4v16M4 12h16" /></svg>
      {{ $t('dashboard.quick.title') }}
    </AppButton>
    <AppModal :open="open" phone-sheet :title="$t('dashboard.quick.title')" @close="open = false">
      <div class="grid gap-2 sm:grid-cols-2">
        <RouterLink v-for="action in actions" :key="action.to" :to="action.to"
          class="pressable flex min-h-14 items-center gap-3 rounded-xl border border-border p-3 text-sm font-medium text-foreground hover:border-primary/60 hover:bg-primary/5 focus-visible:outline-primary">
          <span class="grid size-9 shrink-0 place-items-center rounded-xl bg-primary/10 text-primary">
            <svg class="size-5" aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round" stroke-linecap="round"><path :d="action.icon" /></svg>
          </span>
          {{ $t(action.label) }}
        </RouterLink>
      </div>
    </AppModal>
  </template>
</template>

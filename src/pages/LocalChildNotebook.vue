<script setup lang="ts">
import LearnerPlanner from '@/components/guardian/LearnerPlanner.vue'
import { ref } from 'vue'
import { useProfiles } from '@/composables/useProfiles'
import NotebookCoverEditor from '@/components/guardian/NotebookCoverEditor.vue'
import NotebookAccessNotice from '@/components/profile/NotebookAccessNotice.vue'
import { AppButton } from '@/components/ui'
const { activeProfile } = useProfiles()
const started = ref(false)
</script>

<template>
  <main class="mx-auto max-w-xl space-y-5 p-5">
    <h1 class="text-2xl font-semibold">{{ activeProfile?.display_name }}</h1>
    <NotebookAccessNotice />
    <NotebookCoverEditor />
    <section class="space-y-3 rounded-xl border border-border p-4">
      <h2 class="text-lg font-semibold">{{ $t('profile.family.activity') }}</h2>
      <p v-if="started">{{ $t('profile.family.activityPrompt') }}</p>
      <AppButton @click="started = !started">{{ started ? $t('common.actions.done') : $t('common.actions.continue') }}</AppButton>
    </section>
    <nav class="flex flex-col items-start gap-4 text-primary underline">
      <RouterLink to="/safety/help">{{ $t('profile.family.help') }}</RouterLink>
      <RouterLink v-if="activeProfile?.management_mode === 'adult_managed'" to="/profile/handover">{{ $t('profile.family.handover') }}</RouterLink>
      <RouterLink to="/guardian-gate">{{ $t('profile.family.pair') }}</RouterLink>
      <RouterLink to="/profiles">{{ $t('onboarding.guardianGate.backToProfiles') }}</RouterLink>
    </nav>
    <LearnerPlanner />
  </main>
</template>

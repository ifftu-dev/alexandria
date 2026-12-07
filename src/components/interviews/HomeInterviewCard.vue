<script setup lang="ts">
/**
 * Home's way into the candidate's interviews. Shown only when there is
 * something to act on: an invitation waiting for an answer or an accepted
 * interview still ahead. It carries the next interview's countdown and
 * "Join interview", and a way to the Interviews page.
 */
import { onMounted, onUnmounted } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRouter } from 'vue-router'
import { AppButton } from '@/components/ui'
import NextInterview from './NextInterview.vue'
import { useCandidateInterviews } from '@/composables/useCandidateInterviews'
import { CANDIDATE_INTERVIEWS_PATH } from '@/utils/candidateInterviews'

const { t } = useI18n()
const router = useRouter()
const hiring = useCandidateInterviews()
const { invitations, next, now, hasSomething } = hiring

let clock: ReturnType<typeof setInterval> | undefined

onMounted(() => {
  clock = setInterval(() => hiring.tick(), 30_000)
  void hiring.refresh().catch(() => {})
})
onUnmounted(() => {
  if (clock) clearInterval(clock)
})
</script>

<template>
  <section
    v-if="hasSomething"
    class="mb-6 rounded-2xl border border-primary/30 bg-primary/5 p-4 sm:p-5"
    :aria-label="t('interviews.candidate.home.title')"
    data-testid="home-interviews"
  >
    <div class="mb-3 flex items-center justify-between gap-3">
      <h2 class="text-xs font-semibold uppercase tracking-wide text-primary">{{ t('interviews.candidate.home.title') }}</h2>
      <AppButton variant="ghost" size="sm" class="min-h-11 shrink-0" @click="router.push(CANDIDATE_INTERVIEWS_PATH)">
        {{ t('interviews.candidate.home.open') }}
      </AppButton>
    </div>
    <NextInterview v-if="next" :record="next" :now="now" compact />
    <p v-if="invitations.length" class="text-sm text-foreground" :class="next ? 'mt-3 border-t border-primary/20 pt-3' : ''">
      {{ t('interviews.candidate.home.invitations', { count: invitations.length }, invitations.length) }}
    </p>
  </section>
</template>

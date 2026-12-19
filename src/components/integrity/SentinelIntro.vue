<script setup lang="ts">
// Shown once per profile, the first time an assessment that Sentinel watches
// is opened: what it does, and that raw camera and typing data stay here.
import { computed } from 'vue'
import { useGuidanceSeen } from '@/composables/useGuidanceSeen'
import { AppButton } from '@/components/ui'

const guidance = useGuidanceSeen()
const show = computed(() => guidance.has('sentinel') === false)
</script>

<template>
  <section
    v-if="show"
    class="flex gap-3 rounded-xl border border-primary/30 bg-primary/5 p-4 text-sm"
    aria-labelledby="sentinel-intro-title"
    data-testid="sentinel-intro"
  >
    <span class="grid size-9 shrink-0 place-items-center rounded-xl bg-primary/10 text-primary" aria-hidden="true">
      <svg class="size-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="M9 12.75 11.25 15 15 9.75M12 2.7A12 12 0 0 1 3.6 6 12 12 0 0 0 3 9.75c0 5.6 3.8 10.3 9 11.6 5.2-1.3 9-6 9-11.6 0-1.3-.2-2.6-.6-3.75h-.15c-3.2 0-6.1-1.25-8.25-3.3z" /></svg>
    </span>
    <div class="min-w-0 flex-1">
      <h2 id="sentinel-intro-title" class="font-semibold text-foreground">{{ $t('common.tour.sentinel.title') }}</h2>
      <p class="mt-1 leading-relaxed text-muted-foreground">{{ $t('common.tour.sentinel.body') }}</p>
      <AppButton size="sm" variant="outline" class="mt-3" data-testid="sentinel-intro-dismiss" @click="guidance.mark('sentinel')">{{ $t('common.tour.sentinel.dismiss') }}</AppButton>
    </div>
  </section>
</template>

<script setup lang="ts">
import { computed } from 'vue'
import type { DemoTally } from '@/types'
const props = defineProps<{ tally: DemoTally; needed: number }>()
const total = computed(() => Math.max(1, props.tally.yes + props.tally.no + props.tally.abstain + props.tally.pending))
const pct = (n: number) => `${(n / total.value) * 100}%`
</script>
<template>
  <div>
    <div class="relative flex h-2 overflow-hidden rounded-full bg-foreground/10" role="img" :aria-label="$t('governance.tally.label', { yes: tally.yes, no: tally.no, needed })">
      <span class="h-full bg-success" :style="{ width: pct(tally.yes) }" />
      <span class="h-full bg-error" :style="{ width: pct(tally.no) }" />
      <span class="h-full bg-muted-foreground/40" :style="{ width: pct(tally.abstain) }" />
      <span class="absolute inset-y-0 w-0.5 bg-foreground/70" :style="{ insetInlineStart: pct(needed) }" aria-hidden="true" />
    </div>
    <p class="mt-1.5 flex flex-wrap gap-x-3 gap-y-0.5 text-xs text-muted-foreground">
      <span><b class="font-semibold text-green-700 dark:text-green-400">{{ tally.yes }}</b> {{ $t('governance.tally.for') }}</span>
      <span><b class="font-semibold text-error">{{ tally.no }}</b> {{ $t('governance.tally.against') }}</span>
      <span v-if="tally.abstain">{{ $t('governance.tally.abstain', { count: tally.abstain }) }}</span>
      <span v-if="tally.pending">{{ $t('governance.tally.pending', { count: tally.pending }) }}</span>
      <span class="ms-auto">{{ $t('governance.tally.needs', { needed, total }) }}</span>
    </p>
  </div>
</template>

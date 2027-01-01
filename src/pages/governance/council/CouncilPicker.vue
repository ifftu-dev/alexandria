<script setup lang="ts">
import { decided, reportClosed } from './useCouncils'
import type { CouncilView } from '@/types'
defineProps<{ councils: CouncilView[]; selected?: string }>()
defineEmits<{ select: [id: string] }>()
const open = (council: CouncilView) => council.proposals.filter(p => !decided(p)).length + council.reports.filter(r => !reportClosed(r)).length
</script>
<template>
  <div class="flex gap-2 overflow-x-auto pb-1" role="radiogroup" :aria-label="$t('governance.list.councils')" data-testid="council-chips">
    <button v-for="c in councils" :key="c.id" type="button" role="radio" :aria-checked="c.id === selected" class="shrink-0 rounded-full border px-3.5 py-2 text-sm font-medium" :class="c.id === selected ? 'border-primary bg-primary/10 text-primary-text' : 'border-border bg-card text-muted-foreground'" @click="$emit('select', c.id)">{{ c.name }} <span v-if="open(c)" class="ms-1 text-xs opacity-80">{{ open(c) }}</span></button>
  </div>
</template>

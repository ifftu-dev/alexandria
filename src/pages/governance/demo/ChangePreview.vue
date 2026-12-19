<script setup lang="ts">
import type { DemoChange, DemoProposalKind } from '@/types'
defineProps<{ kind: DemoProposalKind; change: DemoChange }>()
</script>
<template>
  <div v-if="kind === 'taxonomy'">
    <p class="flex flex-wrap items-center gap-1 text-xs text-muted-foreground">
      <span v-if="change.field_icon" aria-hidden="true">{{ change.field_icon }}</span>{{ change.field }}
      <template v-if="change.adds === 'skill'"><span aria-hidden="true">›</span>{{ change.subject }}</template>
    </p>
    <div class="mt-2 flex flex-wrap items-center gap-2">
      <template v-if="change.prerequisite">
        <span class="rounded-lg border border-border px-3 py-2 text-sm">{{ change.prerequisite }}</span>
        <svg class="h-4 w-6 text-muted-foreground rtl:-scale-x-100" viewBox="0 0 24 12" fill="none" stroke="currentColor" stroke-width="1.6" aria-hidden="true"><path d="M1 6h20m-4-4 4 4-4 4" /></svg>
      </template>
      <span class="rounded-lg border-2 border-dashed border-success/60 bg-success/10 px-3 py-2 text-sm font-semibold text-green-700 dark:text-green-400">+ {{ change.name }}</span>
    </div>
    <p class="mt-2 text-xs text-muted-foreground">
      {{ change.adds === 'subject' ? $t('governance.change.newSubject', { field: change.field ?? '' }) : change.prerequisite ? $t('governance.change.newSkillAfter', { prerequisite: change.prerequisite }) : $t('governance.change.newSkill') }}
    </p>
  </div>
  <div v-else>
    <p class="text-xs text-muted-foreground"><span v-if="change.field_icon" aria-hidden="true">{{ change.field_icon }} </span>{{ change.assessment }}</p>
    <div class="mt-2 flex items-end gap-4">
      <span><span class="block text-[11px] uppercase tracking-wide text-muted-foreground">{{ $t('governance.change.now') }}</span><span class="text-2xl font-bold tabular-nums text-muted-foreground line-through decoration-2">{{ change.from_percent }}%</span></span>
      <svg class="mb-2 h-4 w-6 text-muted-foreground rtl:-scale-x-100" viewBox="0 0 24 12" fill="none" stroke="currentColor" stroke-width="1.6" aria-hidden="true"><path d="M1 6h20m-4-4 4 4-4 4" /></svg>
      <span><span class="block text-[11px] uppercase tracking-wide text-muted-foreground">{{ $t('governance.change.proposed') }}</span><span class="text-2xl font-bold tabular-nums" :class="(change.to_percent ?? 0) > (change.from_percent ?? 0) ? 'text-orange-700 dark:text-orange-300' : 'text-primary'">{{ change.to_percent }}%</span></span>
    </div>
    <div class="relative mt-3 h-2 rounded-full bg-foreground/10" aria-hidden="true"><span class="absolute inset-y-0 start-0 rounded-full bg-primary/30" :style="{ width: `${change.from_percent ?? 0}%` }" /><span class="absolute -top-1 h-4 w-0.5 bg-foreground" :style="{ insetInlineStart: `${change.to_percent ?? 0}%` }" /></div>
    <p class="mt-2 text-xs text-muted-foreground">{{ $t('governance.change.passMarkNote') }}</p>
  </div>
</template>

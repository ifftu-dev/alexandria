<script setup lang="ts">
// A phone hub's heading. In the phone layout the top bar carries the title,
// so a hub with no actions shows no header there.
import { usePhoneShell } from '@/composables/usePhoneLayout'

defineProps<{ title: string }>()

const phone = usePhoneShell()
</script>

<template>
  <header v-if="!phone || $slots.default" class="flex min-h-11 flex-wrap items-center justify-between gap-x-3 gap-y-2">
    <h1 v-if="!phone" class="font-serif text-2xl font-bold leading-tight tracking-tight text-foreground">{{ title }}</h1>
    <div class="ms-auto flex flex-wrap items-center justify-end gap-2 empty:hidden"><slot /></div>
  </header>
</template>

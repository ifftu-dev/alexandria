<script setup lang="ts">
// A titled group of `HubRow`s on one card.
import { useId } from 'vue'

defineProps<{ title?: string }>()
const id = useId()
</script>

<template>
  <section class="space-y-2" :aria-labelledby="title ? id : undefined">
    <h2 v-if="title" :id="id" class="text-base font-semibold text-foreground">{{ title }}</h2>
    <ul class="card divide-y divide-border overflow-hidden"><slot /></ul>
  </section>
</template>

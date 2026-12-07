<script setup lang="ts">
import { computed } from 'vue'
import { drawingCells, ink } from './sharedDrawing'
const props = defineProps<{ title: string; summary: string }>()
const cells = computed(() => drawingCells(props.summary))
</script>

<template>
  <div v-if="cells" role="img" :aria-label="title" class="grid w-36 max-w-full grid-cols-6 border border-border">
    <span v-for="(cell, i) in cells" :key="i" class="aspect-square" :class="cell === ink ? 'bg-foreground' : 'bg-background'" />
  </div>
  <p v-else class="whitespace-pre-wrap break-words">{{ summary }}</p>
</template>

<script setup lang="ts">
const PATHS = {
  search: 'M10.5 17a6.5 6.5 0 1 1 0-13 6.5 6.5 0 0 1 0 13zM21 21l-5.5-5.5',
  plus: 'M12 5v14M5 12h14',
  inbox: 'M3 12l3-7h12l3 7v6a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1zm0 0h5a4 4 0 0 0 8 0h5',
  trash: 'M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13M10 11v5m4-5v5',
  pin: 'M14 4l6 6-4 1-4 5-4-4 5-4zM9 15l-5 5',
  write: 'M16.5 4.5l3 3L8 19l-4 1 1-4z',
  back: 'M15 6l-6 6 6 6',
  lock: 'M6 11h12v9H6zM8 11V8a4 4 0 0 1 8 0v3',
  more: 'M5 12h.01M12 12h.01M19 12h.01',
  versions: 'M8 8h12v12H8zM4 16V4h12',
}
defineProps<{ name: keyof typeof PATHS }>()
</script>

<template>
  <svg class="size-4 shrink-0" viewBox="0 0 24 24" fill="none" stroke="currentColor" :stroke-width="name === 'more' ? 3 : 1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <path :d="PATHS[name]" />
  </svg>
</template>

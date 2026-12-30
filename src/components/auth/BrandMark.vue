<script setup lang="ts">
// The launch mark, as the native launch screens draw it (Android
// `drawable/launch_mark.xml`, iOS `LaunchMark.imageset`). Keep them the same.
</script>

<template>
  <svg class="brand-mark" viewBox="0 0 64 64" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <path d="M32 6 8 18v28l24 12 24-12V18L32 6Z" />
    <path d="M32 18v28M16 26l16 8 16-8" />
  </svg>
</template>

<style scoped>
.brand-mark { display: block; width: 100%; height: 100%; overflow: visible; }
</style>

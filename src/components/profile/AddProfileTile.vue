<script setup lang="ts">
defineEmits<{
  click: []
}>()
</script>

<template>
  <button type="button" class="add-wallet pressable" @click="$emit('click')">
    <span class="add-wallet__disc" aria-hidden="true">+</span>
    <span class="add-wallet__name">{{ $t('profile.add.title') }}</span>
    <span class="add-wallet__meta">{{ $t('profile.add.subtitle') }}</span>
  </button>
</template>

<style scoped>
.add-wallet {
  display: flex;
  flex-direction: column;
  align-items: center;
  width: 8.5rem;
  padding: 0.25rem;
  border: 0;
  border-radius: 1rem;
  background: none;
  text-align: center;
  cursor: pointer;
}
.add-wallet:focus-visible { outline: 2px solid var(--app-primary); outline-offset: 4px; }
.add-wallet__disc {
  display: grid;
  place-items: center;
  width: 7.5rem;
  height: 7.5rem;
  border: 2px dashed var(--app-border);
  border-radius: 50%;
  background: color-mix(in srgb, var(--app-card) 45%, transparent);
  color: var(--app-muted-foreground);
  font-size: 2rem;
  font-weight: 300;
  transition: border-color var(--duration-fast), color var(--duration-fast);
}
.add-wallet:hover .add-wallet__disc { border-color: var(--app-primary); color: var(--app-primary-ink); }
.add-wallet__name { margin-top: 0.875rem; font-size: 0.875rem; font-weight: 600; color: var(--app-foreground); }
.add-wallet__meta { margin-top: 0.125rem; font-size: 0.75rem; color: var(--app-muted-foreground); }
@media (max-width: 639px) {
  .add-wallet { width: 6.25rem; }
  .add-wallet__disc { width: 5.5rem; height: 5.5rem; font-size: 1.6rem; }
  .add-wallet__name { margin-top: 0.625rem; font-size: 0.8125rem; }
  .add-wallet__meta { font-size: 0.6875rem; }
}
</style>

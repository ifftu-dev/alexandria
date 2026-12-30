<script setup lang="ts">
// The website's header lockup: the hex mark beside a bold "Alexandria". The
// mark path is the one the site and the app rail use. The mark is where the
// opening lands (`data-launch-target`, see `launchOpening.ts`).
withDefaults(defineProps<{ size?: 'md' | 'lg'; as?: 'h1' | 'div' }>(), { size: 'md', as: 'div' })
</script>

<template>
  <component :is="as" class="brand-lockup" :class="`brand-lockup--${size}`">
    <svg class="brand-lockup__mark" data-launch-target viewBox="0 0 32 32" fill="none" aria-hidden="true">
      <path d="M16 2L4 8v16l12 6 12-6V8L16 2z" stroke="currentColor" stroke-width="2" fill="none" />
      <path d="M16 8v16M8 12l8 4 8-4" stroke="currentColor" stroke-width="2" />
    </svg>
    <span data-launch="word">Alexandria</span>
  </component>
</template>

<style scoped>
.brand-lockup {
  display: flex;
  align-items: center;
  justify-content: center;
  font-weight: 700;
  letter-spacing: -0.02em;
  line-height: 1;
  color: var(--app-foreground);
}
.brand-lockup__mark { flex: none; color: var(--app-primary-ink); }
.brand-lockup--md { gap: 0.55rem; font-size: 1.375rem; }
.brand-lockup--md .brand-lockup__mark { width: 1.875rem; height: 1.875rem; }
.brand-lockup--lg { gap: 0.75rem; font-size: 2.25rem; }
.brand-lockup--lg .brand-lockup__mark { width: 2.75rem; height: 2.75rem; }
@media (max-width: 639px) {
  .brand-lockup--lg { gap: 0.625rem; font-size: 1.875rem; }
  .brand-lockup--lg .brand-lockup__mark { width: 2.25rem; height: 2.25rem; }
}
</style>

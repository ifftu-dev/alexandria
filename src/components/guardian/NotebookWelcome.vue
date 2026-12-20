<script setup lang="ts">
import WelcomeBooks from './WelcomeBooks.vue'
defineEmits<{ link: [] }>()
</script>

<template>
  <section class="welcome" role="tabpanel" aria-labelledby="welcome-title">
    <WelcomeBooks />
    <h2 id="welcome-title" class="text-center text-xl font-bold text-foreground sm:text-3xl">{{ $t('guardian.children.emptyTitle') }}</h2>
    <div class="mx-auto mt-6 grid max-w-3xl gap-3 sm:mt-9 sm:grid-cols-2 sm:gap-5">
      <button type="button" class="choice pressable" aria-labelledby="link-title" aria-describedby="link-description" @click="$emit('link')">
        <span class="symbol bg-primary/10 text-primary-text">
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M10 13a5 5 0 0 0 7.5.5l3-3a5 5 0 0 0-7-7l-1.7 1.7M14 11a5 5 0 0 0-7.5-.5l-3 3a5 5 0 0 0 7 7l1.7-1.7" /></svg>
        </span>
        <span id="link-title" class="font-semibold text-foreground">{{ $t('guardian.children.linkChild') }}</span>
        <span id="link-description" class="description">{{ $t('guardian.children.emptyDescription') }}</span>
        <svg class="arrow" viewBox="0 0 24 24" aria-hidden="true"><path d="M5 12h14m-6-6 6 6-6 6" /></svg>
      </button>
      <RouterLink to="/guardian/local-child" class="choice pressable" aria-labelledby="local-title" aria-describedby="local-description">
        <span class="symbol bg-success/10 text-success-text">
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 19V5a2 2 0 0 1 2-2h12v18H7a2 2 0 0 1 0-4h12M12 7v6m-3-3h6"/></svg>
        </span>
        <span id="local-title" class="font-semibold text-foreground">{{ $t('guardian.notebook.createLocal') }}</span>
        <span id="local-description" class="description">{{ $t('guardian.notebook.localHint') }}</span>
        <svg class="arrow" viewBox="0 0 24 24" aria-hidden="true"><path d="M5 12h14m-6-6 6 6-6 6" /></svg>
      </RouterLink>
    </div>
  </section>
</template>

<style scoped>
.welcome {
  padding: clamp(1rem, 5vh, 4rem) 0;
  background: radial-gradient(ellipse 46% 30% at 50% 30%, color-mix(in srgb, var(--app-primary) 10%, transparent), transparent);
}

.choice {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr) auto;
  overflow-wrap: anywhere;
  align-content: start;
  align-items: center;
  gap: .75rem;
  padding: clamp(1rem, 2vw, 1.5rem);
  text-align: start;
  border: 1px solid var(--app-border);
  border-radius: 1rem;
  background: var(--app-card);
  box-shadow: var(--shadow-sm);
}

.choice:is(:hover, :focus-visible) { border-color: var(--app-primary); }
.choice:is(:hover, :focus-visible) .arrow { color: var(--app-primary-ink); }
.choice svg { width: 1.25rem; height: 1.25rem; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; fill: none; }
.symbol { display: grid; place-items: center; width: 2.5rem; height: 2.5rem; border-radius: .75rem; }
.arrow { grid-area: 1 / 3; color: var(--app-muted-foreground); }
.arrow:dir(rtl) { transform: scaleX(-1); }
.description { grid-column: 1 / -1; color: var(--app-muted-foreground); font-size: .875rem; line-height: 1.55; }

@media (max-width: 639px) {
  .welcome { padding-top: .25rem; }
}
</style>

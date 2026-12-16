<script setup lang="ts">
import NotebookCover from './NotebookCover.vue'
import type { NotebookCover as Cover } from '@/types'

defineEmits<{ link: [] }>()

const covers: Cover[] = [
  { cover_preset: 'garden', accent_color: 'teal', chart_pattern: 'striped', cover_image: null, cover_story: '' },
  { cover_preset: 'stars', accent_color: 'violet', chart_pattern: 'dotted', cover_image: null, cover_story: '' },
  { cover_preset: 'paper_fox', accent_color: 'copper', chart_pattern: 'solid', cover_image: null, cover_story: '' },
]
</script>

<template>
  <section class="welcome" role="tabpanel" aria-labelledby="welcome-title">
    <div aria-hidden="true" class="books">
      <svg viewBox="0 0 320 150" fill="currentColor" class="absolute inset-0 h-full w-full text-primary">
        <path d="M37 48q2 11 11 12-9 1-11 12-2-11-11-12 9-1 11-12ZM274 87q2 8 9 10-7 1-9 10-2-9-9-10 7-2 9-10Z" />
        <path opacity=".55" d="M255 14q2 9 9 10-7 1-9 10-2-9-9-10 7-1 9-10ZM62 103l4 5-4 5-4-5Z" />
        <circle cx="73" cy="26" r="3" /><circle cx="289" cy="55" r="2" />
      </svg>
      <NotebookCover v-for="cover in covers" :key="cover.cover_preset" :cover="cover" />
    </div>
    <h2 id="welcome-title" class="text-center text-xl font-bold text-foreground sm:text-3xl">{{ $t('guardian.children.emptyTitle') }}</h2>
    <div class="mx-auto mt-6 grid max-w-3xl gap-3 sm:mt-9 sm:grid-cols-2 sm:gap-5">
      <button type="button" class="choice pressable" aria-labelledby="link-title" aria-describedby="link-description" @click="$emit('link')">
        <span class="symbol bg-primary/10 text-primary">
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M10 13a5 5 0 0 0 7.5.5l3-3a5 5 0 0 0-7-7l-1.7 1.7M14 11a5 5 0 0 0-7.5-.5l-3 3a5 5 0 0 0 7 7l1.7-1.7" /></svg>
        </span>
        <span id="link-title" class="font-semibold text-foreground">{{ $t('guardian.children.linkChild') }}</span>
        <span id="link-description" class="description">{{ $t('guardian.children.emptyDescription') }}</span>
        <svg class="arrow" viewBox="0 0 24 24" aria-hidden="true"><path d="M5 12h14m-6-6 6 6-6 6" /></svg>
      </button>
      <RouterLink to="/guardian/local-child" class="choice pressable" aria-labelledby="local-title" aria-describedby="local-description">
        <span class="symbol bg-success/10 text-success">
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

.books {
  position: relative;
  display: grid;
  place-items: center;
  width: min(100%, 20rem);
  aspect-ratio: 320/150;
  margin: 0 auto 1rem;
}

.books .notebook-cover {
  grid-area: 1 / 1;
  width: 26%;
  color: color-mix(in srgb, var(--notebook-accent), var(--app-foreground) 30%);
  box-shadow: inset 1px 0 0 color-mix(in srgb, white 30%, transparent), 0 4px 0 var(--app-card), 0 12px 18px color-mix(in srgb, black 18%, transparent);
}

.books .notebook-cover:first-of-type { transform: translate(-66%, 8%) rotate(-16deg); }
.books .notebook-cover:nth-of-type(2) { transform: translate(66%, 8%) rotate(16deg); }
.books .notebook-cover:last-of-type { transform: translateY(-6%); }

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
.choice:is(:hover, :focus-visible) .arrow { color: var(--app-primary); }
.choice svg { width: 1.25rem; height: 1.25rem; stroke: currentColor; stroke-width: 1.8; stroke-linecap: round; stroke-linejoin: round; fill: none; }
.symbol { display: grid; place-items: center; width: 2.5rem; height: 2.5rem; border-radius: .75rem; }
.arrow { grid-area: 1 / 3; color: var(--app-muted-foreground); }
.arrow:dir(rtl) { transform: scaleX(-1); }
.description { grid-column: 1 / -1; color: var(--app-muted-foreground); font-size: .875rem; line-height: 1.55; }

@media (max-width: 639px) {
  .welcome { padding-top: .25rem; }
  .books { max-width: 15rem; }
}
</style>

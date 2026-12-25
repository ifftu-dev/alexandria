<script setup lang="ts">
// The finish of onboarding, on Home itself: one compact card with the next
// step, above the learner's real Home. Shown once per new wallet; taking the
// step or closing it brings back the ordinary greeting. The guided tour is
// offered here instead of starting by itself.
import { useRouter } from 'vue-router'
import { useArrival } from '@/composables/useArrival'
import { useTourRequest } from '@/composables/useTourRequest'
import OnboardingScene from './OnboardingScene.vue'

const props = defineProps<{
  name: string
  course: { id: string; title: string } | null
  /** The chosen goal the course shares a skill with; null when none does. */
  goal: string | null
  canTeach: boolean
}>()
const router = useRouter()
const { end } = useArrival()
const tour = useTourRequest()

function go() {
  end()
  void router.push(props.course ? `/courses/${props.course.id}` : { path: '/goals', query: { add: '1' } })
}
function teach() {
  end()
  void router.push('/instructor/composer/new')
}
function showAround() {
  end()
  tour.request()
}
</script>

<template>
  <section class="arr" aria-labelledby="arrival-title" data-testid="home-arrival">
    <div class="arr-pic"><OnboardingScene beam banner /></div>
    <div class="arr-body">
      <h1 id="arrival-title">{{ name ? $t('dashboard.home.arrival.title', { name }) : $t('dashboard.home.arrival.titlePlain') }}</h1>
      <p v-if="course" class="arr-next">
        <strong>{{ course.title }}</strong>
        <span>{{ goal ? $t('dashboard.home.arrival.forGoal', { goal }) : $t('dashboard.home.arrival.firstCourse') }}</span>
      </p>
      <div class="arr-go">
        <button type="button" class="arr-cta pressable" data-next @click="go">{{ course ? $t('dashboard.home.arrival.view') : $t('dashboard.home.arrival.setGoal') }}</button>
        <button v-if="canTeach" type="button" class="arr-quiet pressable" @click="teach">{{ $t('dashboard.home.arrival.teach') }}</button>
        <button type="button" class="arr-quiet pressable" data-tour-offer @click="showAround">{{ $t('dashboard.home.arrival.tour') }}</button>
      </div>
    </div>
    <button type="button" class="arr-x pressable" :aria-label="$t('dashboard.home.arrival.dismiss')" @click="end">
      <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path stroke-linecap="round" d="M6 6l12 12M18 6 6 18" /></svg>
    </button>
  </section>
</template>

<style scoped>
.arr { position: relative; display: flex; overflow: hidden; margin-bottom: 1.75rem; border: 1px solid var(--app-border); border-radius: 1.25rem; background: var(--app-card); }
.arr-pic { position: relative; flex: none; width: 10.5rem; --scene-x: 50%; }
.arr-body { flex: 1; min-width: 0; padding: 1.25rem 3.25rem 1.25rem 1.5rem; }
[dir='rtl'] .arr-body { padding: 1.25rem 1.5rem 1.25rem 3.25rem; }
.arr h1 { margin: 0; font-family: 'Libre Baskerville', 'DM Serif Display', Georgia, serif; font-size: 1.75rem; font-weight: 400; letter-spacing: -0.03em; line-height: 1.15; color: var(--app-foreground); overflow-wrap: anywhere; }
.arr-next { display: flex; flex-wrap: wrap; gap: 0 0.625rem; margin: 0.5rem 0 0; font-size: 0.9375rem; line-height: 1.5; }
.arr-next strong { font-weight: 600; color: var(--app-foreground); }
.arr-next span { color: var(--app-muted-foreground); }
.arr-go { display: flex; flex-wrap: wrap; align-items: center; gap: 0.25rem 0.5rem; margin-top: 0.875rem; }
.arr-go button { min-height: 2.75rem; padding: 0.375rem 1rem; border: 0; border-radius: 0.75rem; font-size: 0.875rem; font-weight: 600; cursor: pointer; }
.arr-cta { background: var(--app-primary); color: var(--app-primary-foreground); }
.arr-cta:hover { background: var(--app-primary-hover); }
.arr-quiet { background: none; color: var(--app-primary-ink); }
.arr-quiet:hover { background: var(--app-muted); }
.arr-x { position: absolute; inset-block-start: 0.375rem; inset-inline-end: 0.375rem; display: grid; place-items: center; width: 2.75rem; height: 2.75rem; border: 0; border-radius: 50%; background: none; color: var(--app-muted-foreground); cursor: pointer; }
.arr-x svg { width: 1.125rem; height: 1.125rem; }
@media (max-width: 639px) {
  .arr-pic { width: 5.25rem; }
  .arr-body, [dir='rtl'] .arr-body { padding: 1rem; }
  .arr h1 { padding-inline-end: 2.25rem; font-size: 1.5rem; }
  .arr-next { display: block; font-size: 0.875rem; }
  .arr-next strong, .arr-next span { display: block; }
  .arr-go button { padding-inline: 0.875rem; }
  .arr-quiet { padding-inline: 0.5rem; }
}
</style>

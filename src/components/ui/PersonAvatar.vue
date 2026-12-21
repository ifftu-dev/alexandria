<script setup lang="ts">
// Initials on a colour drawn from the person's DID, so one person keeps one colour.
import { computed } from 'vue'
import { hueOf, initialsOf } from '@/utils/personSearch'

const props = withDefaults(defineProps<{ name: string, seed: string, size?: 'sm' | 'md' }>(), { size: 'md' })
const style = computed(() => ({ '--person-hue': hueOf(props.seed) }))
</script>

<template>
  <span class="person-avatar" :class="`person-avatar--${size}`" :style="style" aria-hidden="true">{{ initialsOf(name) }}</span>
</template>

<style scoped>
.person-avatar {
  display: inline-grid;
  place-items: center;
  flex: none;
  border-radius: 9999px;
  font-weight: 700;
  --person-avatar-background: hsl(var(--person-hue) 45% 32%);
  background: var(--person-avatar-background);
  color: #fff;
  color: contrast-color(var(--person-avatar-background));
}
.person-avatar--md { width: 2.25rem; height: 2.25rem; font-size: .75rem; }
.person-avatar--sm { width: 1.75rem; height: 1.75rem; font-size: .625rem; }
</style>

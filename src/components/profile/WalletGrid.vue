<script setup lang="ts">
import type { ProfileSummary } from '@/types'
import AddProfileTile from './AddProfileTile.vue'
import ProfileTile from './ProfileTile.vue'

defineProps<{ profiles: readonly ProfileSummary[]; locked?: boolean }>()
defineEmits<{ select: [id: string]; add: [] }>()
</script>

<template>
  <ul class="ps-grid" role="list" data-picker-grid :inert="locked || undefined" :class="{ 'opacity-60': locked }">
    <li v-for="profile in profiles" :key="profile.id">
      <ProfileTile :profile="profile" :disabled="locked" @select="$emit('select', $event)" />
    </li>
    <li>
      <AddProfileTile :disabled="locked" @click="$emit('add')" />
    </li>
  </ul>
</template>

<style scoped>
.ps-grid { display: flex; flex-wrap: wrap; justify-content: center; gap: 2rem 1.5rem; }
@media (max-width: 899px) {
  .ps-grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 1.75rem 0.375rem; max-width: 25.625rem; margin-inline: auto; }
}
</style>

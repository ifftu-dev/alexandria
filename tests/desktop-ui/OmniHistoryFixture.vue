<script setup lang="ts">
import { onMounted } from 'vue'
import { useRoute } from 'vue-router'
import OmniSearch from '@/components/omni/OmniSearch.vue'
import { useOmniSearch } from '@/composables/useOmniSearch'

// The search palette over a page, opened with an empty field so its
// remembered rows show.
const route = useRoute()
const search = useOmniSearch()
onMounted(() => search.open())
</script>

<template>
  <main class="mx-auto grid max-w-3xl gap-3 p-6">
    <button type="button" class="btn btn-secondary btn-sm justify-self-start" @click="search.open()">Open search</button>
    <output>{{ route.fullPath }}</output>
    <div v-for="n in 4" :key="n" class="card p-4">
      <p class="font-medium">Course {{ n }}</p>
      <p class="text-sm text-muted-foreground">A page under the palette.</p>
    </div>
  </main>
  <OmniSearch />
</template>

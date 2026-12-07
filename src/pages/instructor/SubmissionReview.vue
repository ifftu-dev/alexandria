<script setup lang="ts">
import { computed } from 'vue'
import { useRoute } from 'vue-router'
import AttemptReview from '@/components/course/AttemptReview.vue'
import PluginSubmissionReview from '@/components/course/PluginSubmissionReview.vue'

const route = useRoute()
const course = computed(() => typeof route.query.course === 'string' ? route.query.course : undefined)
</script>

<template>
  <AttemptReview v-if="course" :key="route.fullPath" :course-id="course" :attempt-id="String(route.params.id)" :claim="route.query.claim === '1'" />
  <PluginSubmissionReview v-else :key="String(route.params.id)" :submission-id="String(route.params.id)" />
</template>

<script setup lang="ts">
import { computed } from 'vue'

const props = defineProps<{ code: string }>()
const learner = computed(() => {
  try {
    const encoded = props.code.trim().replace(/-/g, '+').replace(/_/g, '/')
    const bytes = Uint8Array.from(atob(encoded), char => char.charCodeAt(0))
    const invite: unknown = JSON.parse(new TextDecoder().decode(bytes))
    if (!invite || typeof invite !== 'object' || !('child_did' in invite)
      || typeof invite.child_did !== 'string' || !invite.child_did) return null
    const name = 'display_name' in invite && typeof invite.display_name === 'string' ? invite.display_name : ''
    return { name, did: invite.child_did }
  } catch { return null }
})
</script>

<template>
  <div v-if="learner" class="space-y-1 rounded-lg border p-3 text-sm" aria-live="polite">
    <strong>{{ learner.name || learner.did }}</strong>
    <p v-if="learner.name" class="break-all text-xs">{{ learner.did }}</p>
    <p>{{ $t('learn.notebook.activeExample') }}</p>
  </div>
</template>

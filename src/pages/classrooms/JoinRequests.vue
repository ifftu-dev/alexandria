<template>
  <div>
    <!-- Header -->
    <div class="border-b border-border px-6 py-4 flex items-center gap-3">
      <RouterLink
        :to="{ name: 'classroom', params: { id: classroomId } }"
        class="text-muted-foreground hover:text-foreground transition-colors"
      >
        ← {{ $t('common.actions.back') }}
      </RouterLink>
      <div>
        <h1 class="text-xl font-bold text-foreground">{{ $t('classrooms.requests.title') }}</h1>
        <p class="text-sm text-muted-foreground">{{ currentClassroom?.name }}</p>
      </div>
    </div>

    <div class="max-w-2xl mx-auto px-4 sm:px-6 py-8">
      <EmptyState v-if="joinRequests.length === 0" illustration="inbox" :title="$t('classrooms.requests.empty')">
        <template #action>
          <AppButton variant="outline" @click="$router.push({ name: 'classroom', params: { id: classroomId } })">
            {{ currentClassroom?.name || $t('common.actions.back') }}
          </AppButton>
        </template>
      </EmptyState>

      <!-- Requests list: an approved or denied request leaves while the rest
           move up (full motion only). -->
      <MotionList v-else class="space-y-3">
        <div
          v-for="req in joinRequests"
          :key="req.id"
          data-testid="classroom-join-request"
          class="card p-4 flex flex-wrap items-start justify-between gap-4"
        >
          <div class="min-w-0 flex-1 basis-56">
            <div class="flex min-w-0 text-sm">
              <PersonByline :lead="{ display_name: req.display_name, username: req.username ?? null }" role="member" />
            </div>
            <div v-if="req.message" class="text-xs text-muted-foreground mt-1 italic break-words">
              "{{ req.message }}"
            </div>
            <div class="text-xs text-muted-foreground mt-1">
              {{ formatTime(req.requested_at) }}
            </div>
            <!-- The account is secondary detail, for telling apart people
                 who share a name or have none. -->
            <details class="mt-1 text-xs text-muted-foreground">
              <summary class="cursor-pointer select-none">{{ $t('classrooms.requests.account') }}</summary>
              <p data-testid="classroom-request-account" class="mt-1 font-mono break-all">{{ req.stake_address }}</p>
            </details>
          </div>

          <div class="flex gap-2 flex-shrink-0">
            <AppButton
              variant="secondary"
              size="xs"
              :disabled="processing === req.id"
              @click="handleDeny(req)"
            >
              {{ $t('classrooms.requests.deny') }}
            </AppButton>
            <AppButton
              variant="primary"
              size="xs"
              :disabled="processing === req.id"
              :loading="processing === req.id"
              @click="handleApprove(req)"
            >
              {{ $t('classrooms.requests.approve') }}
            </AppButton>
          </div>
        </div>
      </MotionList>
    </div>
  </div>
</template>

<script setup lang="ts">
import { ref, computed, onBeforeUnmount, onMounted, watch } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useClassroom } from '@/composables/useClassroom'
import { EmptyState, MotionList } from '@/components/ui'
import AppButton from '@/components/ui/AppButton.vue'
import PersonByline from '@/components/ui/PersonByline.vue'
import type { JoinRequest } from '@/types'

const route = useRoute()
const router = useRouter()
const classroomId = computed(() => route.params.id as string)

const {
  currentClassroom,
  joinRequests,
  removedClassroomId,
  enterClassroom,
  exitClassroom,
  approveRequest,
  denyRequest,
} = useClassroom()

let view = 0
onMounted(async () => {
  view = await enterClassroom(classroomId.value)
})
onBeforeUnmount(() => exitClassroom(view))
watch(removedClassroomId, (id) => {
  if (id && id === classroomId.value) void router.replace({ name: 'classrooms' })
})

const processing = ref<string | null>(null)

function formatTime(iso: string): string {
  try {
    return new Date(iso).toLocaleString()
  } catch {
    return iso
  }
}

async function handleApprove(req: JoinRequest) {
  processing.value = req.id
  try {
    await approveRequest(classroomId.value, req.stake_address)
  } finally {
    processing.value = null
  }
}

async function handleDeny(req: JoinRequest) {
  processing.value = req.id
  try {
    await denyRequest(classroomId.value, req.stake_address)
  } finally {
    processing.value = null
  }
}
</script>

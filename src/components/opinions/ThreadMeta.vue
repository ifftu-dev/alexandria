<script setup lang="ts">
import { computed } from 'vue'
import { useI18n } from 'vue-i18n'
import PersonByline from '@/components/ui/PersonByline.vue'
import type { PersonRef } from '@/types'
import { shortAge } from '@/utils/shortAge'

const props = defineProps<{ author: PersonRef; createdAt: number; topic?: string; topicIcon?: string | null; own?: boolean; edited?: boolean; op?: boolean }>()

const { t, locale } = useI18n()
const age = computed(() => shortAge(t, locale.value, props.createdAt))
</script>
<template>
  <div class="flex min-w-0 flex-wrap items-center gap-x-1.5 gap-y-1 text-xs text-muted-foreground">
    <template v-if="own">
      <span class="flex h-[1.375rem] w-[1.375rem] shrink-0 items-center justify-center rounded-full bg-primary/15 text-primary" aria-hidden="true">
        <svg class="h-3 w-3" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="8" r="3" /><path d="M5 21v-2a7 7 0 0 1 14 0v2" /></svg>
      </span>
      <span class="ms-0.5 font-medium text-foreground">{{ $t('opinions.threads.you') }}</span>
    </template>
    <PersonByline v-else class="font-medium text-foreground" :lead="author" role="author" linkable presence="discussions" />
    <span v-if="op" class="rounded bg-primary/10 px-1.5 py-px text-[10px] font-semibold uppercase tracking-wide text-primary-text">{{ $t('opinions.threads.authorTag') }}</span>
    <span aria-hidden="true">·</span>
    <time :datetime="new Date(createdAt * 1000).toISOString()" :title="new Date(createdAt * 1000).toLocaleString()">{{ age }}</time>
    <span v-if="edited">· {{ $t('opinions.threads.edited') }}</span>
    <span v-if="topic" class="ms-1 inline-flex items-center gap-1 rounded-full bg-muted px-2 py-0.5 font-medium text-foreground/80"><span v-if="topicIcon" aria-hidden="true">{{ topicIcon }}</span>{{ topic }}</span>
  </div>
</template>

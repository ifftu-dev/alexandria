<script setup lang="ts">
import SharedDrawing from '@/components/guardian/SharedDrawing.vue'
import type { GuardianActivityItemRecord } from '@/types'
import NotebookTime from './NotebookTime.vue'

defineProps<{ item: GuardianActivityItemRecord }>()
</script>
<template>
  <article class="min-w-0 space-y-2 break-words">
    <h3 v-if="item.title || item.item_kind === 'help_request'" class="font-semibold">{{ item.title || $t('guardian.notebook.help') }}</h3>
    <SharedDrawing v-if="item.item_kind === 'share_item' && item.data.item_kind === 'drawing'" :title="item.title" :summary="item.summary" />
    <template v-else-if="['assessment_outcome','submission_outcome'].includes(item.item_kind) && typeof item.data.score === 'number'">
      <p>{{ $t('learn.notebook.score', { score: Math.round(item.data.score * 100) }) }}</p>
      <p v-if="item.evidence_level === 'evidence' && typeof item.data.full_credit_items === 'number' && typeof item.data.graded_items === 'number'">
        {{ $t('learn.notebook.gradedItems', { full: item.data.full_credit_items, total: item.data.graded_items }) }}
      </p>
      <p v-if="item.evidence_level === 'evidence' && typeof item.data.credential_id === 'string'" class="break-all">{{ item.data.credential_id }}</p>
    </template>
    <p v-else class="whitespace-pre-wrap">{{ item.summary }}</p>
    <p v-if="typeof item.data.feedback === 'string' && (item.data.feedback !== item.summary || typeof item.data.score === 'number')" class="whitespace-pre-wrap">{{ item.data.feedback }}</p>
    <p v-if="item.item_kind === 'share_item' && typeof item.data.help_style === 'string' && ['let_me_try_first', 'work_it_out_with_me', 'just_showing'].includes(item.data.help_style)">{{ $t('learn.notebook.' + item.data.help_style) }}</p>
    <blockquote v-if="typeof item.data.learner_words === 'string'" class="whitespace-pre-wrap border-s-2 border-border ps-3">{{ item.data.learner_words }}</blockquote>
    <NotebookTime :date="item.received_at" />
  </article>
</template>

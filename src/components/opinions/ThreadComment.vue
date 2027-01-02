<script setup lang="ts">
import { ref, computed } from 'vue'
import ThreadVotes from './ThreadVotes.vue'
import ThreadActions from './ThreadActions.vue'
import ThreadMeta from './ThreadMeta.vue'
import { AppButton } from '@/components/ui'
import type { DiscussionItem, DiscussionAction } from '@/types'
import { vFormulaText } from '@/utils/formulas'
const props = defineProps<{ item: DiscussionItem; items: DiscussionItem[]; actor: string; eligible: boolean; busy: boolean; depth: number; sort: string; opDid?: string }>()
const emit = defineEmits<{ act: [item: DiscussionItem, action: DiscussionAction, parent?: string, done?: (success: boolean) => void] }>()
const collapsed = ref(false)
const mode = ref<'reply' | 'edit' | null>(null)
const body = ref('')
const consent = ref(false)
const children = computed(() => props.items.filter(c => c.parent_id === props.item.id).sort((a, b) => props.sort === 'top' ? b.score - a.score || a.created_at - b.created_at : a.created_at - b.created_at))
function edit() { mode.value = 'edit'; body.value = props.item.body; consent.value = false }
function reply() { mode.value = 'reply'; body.value = ''; consent.value = false }
function submit() {
  if (!body.value.trim() || !consent.value) return
  emit('act', props.item, { kind: mode.value === 'edit' ? 'edit_comment' : 'comment', body: body.value.trim() }, mode.value === 'reply' ? props.item.id : undefined, success => { if (success) { mode.value = null; body.value = ''; consent.value = false } })
}
</script>
<template>
  <article class="comment mt-5 min-w-0" :class="depth > 1 ? 'nested ps-3 sm:ps-5' : ''">
    <div class="flex items-center gap-2"><button type="button" :aria-expanded="!collapsed" :aria-label="$t('opinions.threads.collapse')" class="order-last ms-auto flex h-6 w-6 shrink-0 items-center justify-center rounded text-xs text-muted-foreground hover:bg-muted" @click="collapsed = !collapsed">{{ collapsed ? '+' : '−' }}</button><ThreadMeta :author="{ ...item.author, did: item.author_did }" :created-at="item.created_at" :own="item.author_did === actor" :edited="item.edited" :op="item.author_did === opDid" /></div>
    <template v-if="!collapsed">
      <p class="ms-8 mt-1.5 whitespace-pre-wrap break-words text-sm leading-relaxed" :class="item.deleted ? 'italic text-muted-foreground' : ''" v-formula-text="item.deleted ? $t('opinions.threads.deletedComment') : item.body" />
      <div v-if="!item.deleted" class="ms-7 mt-2 flex flex-wrap items-center gap-2"><ThreadVotes :score="item.score" :vote="item.my_vote" :disabled="busy" @vote="emit('act', item, { kind: 'vote', value: $event })" /><button v-if="depth < 8" type="button" :disabled="!eligible || busy" class="inline-flex items-center gap-1 rounded-full px-2.5 py-1.5 text-xs font-medium text-muted-foreground hover:bg-muted/60 disabled:opacity-40" @click="reply"><svg class="h-3.5 w-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M9 14 4 9l5-5M4 9h10a6 6 0 0 1 6 6v5" stroke-linecap="round" stroke-linejoin="round" /></svg>{{ $t('opinions.threads.reply') }}</button>
      <ThreadActions class="ms-auto" :item="item" :owner="actor === item.author_did" :can-edit="eligible" :busy="busy" @edit="edit" @act="emit('act', item, $event)" /></div>
      <form v-if="mode" class="mt-3 space-y-3" @submit.prevent="submit"><textarea v-model="body" maxlength="10000" required rows="3" :aria-label="$t('opinions.threads.commentLabel')" class="input w-full text-sm" /><label class="flex gap-2 text-xs text-muted-foreground"><input v-model="consent" type="checkbox" />{{ $t('opinions.threads.commentDisclosure') }}</label><div class="flex gap-3"><AppButton type="submit" size="sm" :disabled="busy || !body.trim() || !consent">{{ $t('opinions.threads.submit') }}</AppButton><button type="button" class="text-xs" @click="mode = null">{{ $t('common.actions.cancel') }}</button></div></form>
      <ThreadComment v-for="child in children" :key="child.id" :item="child" :items="items" :actor="actor" :eligible="eligible" :busy="busy" :depth="depth + 1" :sort="sort" :op-did="opDid" @act="(item, action, parent, done) => emit('act', item, action, parent, done)" />
    </template>
  </article>
</template>
<style scoped>
.comment.nested { position: relative; margin-inline-start: .6875rem; border-inline-start: 2px solid color-mix(in srgb, var(--app-border) 70%, transparent); }
</style>

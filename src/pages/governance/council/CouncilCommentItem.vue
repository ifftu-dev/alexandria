<script setup lang="ts">
import { computed, ref } from 'vue'
import { useI18n } from 'vue-i18n'
import { shortAge } from '@/utils/shortAge'
import { AppButton } from '@/components/ui'
import PersonAvatar from './PersonAvatar.vue'
import { personById, personName } from './useCouncils'
import type { CouncilComment, CouncilView } from '@/types'
import { vFormulaText } from '@/utils/formulas'

defineOptions({ name: 'CouncilCommentItem' })
const props = defineProps<{ comment: CouncilComment; all: CouncilComment[]; council: CouncilView; now: number; proposerId: string; open: boolean; busy: boolean; depth: number }>()
const emit = defineEmits<{ reply: [parentId: string, body: string, done: () => void] }>()
const { t, locale } = useI18n()
const author = computed(() => personById(props.council, props.comment.author_id))
const children = computed(() => props.all.filter(c => c.parent_id === props.comment.id))
const collapsed = ref(false)
const replying = ref(false)
const body = ref('')
function send() {
  if (!body.value.trim()) return
  emit('reply', props.comment.id, body.value.trim(), () => { body.value = ''; replying.value = false })
}
</script>
<template>
  <article class="comment mt-5 min-w-0" :class="depth > 1 ? 'nested ps-3 sm:ps-5' : ''">
    <div class="flex items-center gap-2 text-xs text-muted-foreground">
      <PersonAvatar :person="author" :size="22" />
      <span class="font-medium text-foreground">{{ personName(t, author) }}</span>
      <span v-if="comment.author_id === proposerId" class="rounded bg-primary/10 px-1.5 py-px text-[10px] font-semibold uppercase tracking-wide text-primary-text">{{ $t('governance.authorTag') }}</span>
      <span v-else-if="author?.seat" class="rounded bg-muted px-1.5 py-px text-[10px] font-semibold uppercase tracking-wide text-muted-foreground">{{ $t('governance.councilTag') }}</span>
      <span aria-hidden="true">·</span>
      <time :datetime="new Date(comment.created_at * 1000).toISOString()">{{ shortAge(t, locale, comment.created_at, now) }}</time>
      <button v-if="children.length" type="button" :aria-expanded="!collapsed" :aria-label="$t('opinions.threads.collapse')" class="ms-auto flex h-6 w-6 items-center justify-center rounded hover:bg-muted" @click="collapsed = !collapsed">{{ collapsed ? '+' : '−' }}</button>
    </div>
    <template v-if="!collapsed">
      <p class="ms-8 mt-1.5 whitespace-pre-wrap break-words text-sm leading-relaxed" v-formula-text="comment.body" />
      <button v-if="open && depth < 6" type="button" :disabled="busy" class="ms-7 mt-1.5 inline-flex items-center gap-1 rounded-full px-2.5 py-1.5 text-xs font-medium text-muted-foreground hover:bg-muted/60 disabled:opacity-40" @click="replying = !replying">
        <svg class="h-3.5 w-3.5 rtl:-scale-x-100" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M9 14 4 9l5-5M4 9h10a6 6 0 0 1 6 6v5" stroke-linecap="round" stroke-linejoin="round" /></svg>{{ $t('opinions.threads.reply') }}
      </button>
      <form v-if="replying" class="ms-8 mt-2 space-y-2" @submit.prevent="send">
        <textarea v-model="body" rows="2" maxlength="4000" :aria-label="$t('governance.discussion.replyLabel')" class="input w-full text-sm" />
        <div class="flex gap-3"><AppButton type="submit" size="sm" :disabled="busy || !body.trim()">{{ $t('opinions.threads.reply') }}</AppButton><button type="button" class="text-xs text-muted-foreground" @click="replying = false">{{ $t('common.actions.cancel') }}</button></div>
      </form>
      <CouncilCommentItem v-for="child in children" :key="child.id" :comment="child" :all="all" :council="council" :now="now" :proposer-id="proposerId" :open="open" :busy="busy" :depth="depth + 1" @reply="(id, text, done) => emit('reply', id, text, done)" />
    </template>
  </article>
</template>
<style scoped>
.comment.nested { margin-inline-start: .6875rem; border-inline-start: 2px solid color-mix(in srgb, var(--app-border) 70%, transparent); }
</style>

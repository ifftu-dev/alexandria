<script setup lang="ts">
import { ref, computed, onMounted, onBeforeUnmount, watch, nextTick } from 'vue'
import { useRoute, useRouter } from 'vue-router'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import VideoPlayer from '@/components/course/VideoPlayer.vue'
import ThreadVotes from '@/components/opinions/ThreadVotes.vue'
import ThreadMeta from '@/components/opinions/ThreadMeta.vue'
import { AppButton, EmptyState } from '@/components/ui'
import ThreadThumbnail from '@/components/opinions/ThreadThumbnail.vue'
import ThreadActions from '@/components/opinions/ThreadActions.vue'
import ThreadComment from '@/components/opinions/ThreadComment.vue'
import ThreadComposer from '@/components/opinions/ThreadComposer.vue'
import type { DiscussionAccess, DiscussionItem, DiscussionAction, DiscussionContent, OpinionRow, SubjectFieldInfo } from '@/types'
import { vFormulaText } from '@/utils/formulas'
const { invoke } = useLocalApi()
const { t } = useI18n()
const route = useRoute()
const router = useRouter()
const rows = ref<DiscussionItem[]>([])
const access = ref<DiscussionAccess | null>(null)
const fields = ref<SubjectFieldInfo[]>([])
const error = ref('')
const busy = ref(false)
const loading = ref(true)
const editing = ref(false)
const comment = ref('')
const consent = ref(false)
const sort = ref('top')
let timer: ReturnType<typeof setInterval> | undefined
let generation = 0
const post = computed(() => rows.value.find(r => r.id === route.params.id))
const eligible = computed(() => !!post.value && !post.value.deleted && !!access.value?.eligible_fields.includes(post.value.subject_field_id))
const topicInfo = computed(() => fields.value.find(f => f.id === post.value?.subject_field_id))
const topic = computed(() => topicInfo.value?.name)
const composer = ref<HTMLTextAreaElement | null>(null)
const writing = ref(false)
async function startWriting() { writing.value = true; await nextTick(); composer.value?.focus() }
const domain = (url: string) => { try { return new URL(url).hostname.replace(/^www\./, '') } catch { return url } }
const authorName = computed(() => post.value?.author.display_name ?? (post.value?.author.username ? `@${post.value.author.username}` : t('opinions.threads.theAuthor')))
const relatedRows = ref<DiscussionItem[]>([])
const related = computed(() => relatedRows.value.filter(r => r.id !== post.value?.id).slice(0, 3))
watch(() => post.value?.subject_field_id, async id => {
  if (!id) return
  try { relatedRows.value = await invoke<DiscussionItem[]>('list_discussions', { subjectFieldId: id, sort: 'top', offset: 0 }) } catch { relatedRows.value = [] }
}, { immediate: true })
const sorts = [['top', 'opinions.threads.top'], ['old', 'opinions.threads.oldest']] as const
const comments = computed(() => rows.value.filter(r => r.parent_id === post.value?.id).sort((a,b) => sort.value === 'top' ? b.score - a.score || a.created_at - b.created_at : a.created_at - b.created_at))
async function load() {
  const ticket = ++generation
  const id = String(route.params.id)
  try {
    const all: DiscussionItem[] = []
    let batch: DiscussionItem[]
    do {
      batch = await invoke<DiscussionItem[]>('list_discussions', { threadId: id, sort: 'new', offset: all.length })
      all.push(...batch)
    } while (batch.length === 200 && ticket === generation)
    if (ticket === generation && !all.length) {
      const legacy = await invoke<OpinionRow | null>('get_opinion', { opinionId: id })
      if (legacy && ticket === generation) { await router.replace(`/discussions/legacy/${id}`); return }
    }
    if (ticket === generation) { rows.value = all; error.value = '' }
  } catch (e) { if (ticket === generation) error.value = String(e) }
  finally { loading.value = false }
}
async function act(item: DiscussionItem, action: DiscussionAction, parent?: string, done?: (success: boolean) => void) {
  busy.value = true; error.value = ''
  try {
    await invoke('act_on_discussion', { req: { entity_id: item.id, thread_id: item.thread_id, parent_id: parent, subject_field_id: item.subject_field_id, action } })
    await load()
    done?.(true)
    return true
  } catch (e) { error.value = String(e); done?.(false); return false }
  finally { busy.value = false }
}
async function addComment() {
  if (post.value && comment.value.trim() && consent.value && await act(post.value, { kind: 'comment', body: comment.value.trim() }, post.value.id)) { comment.value = ''; consent.value = false }
}
async function edit(content: DiscussionContent) {
  if (post.value && await act(post.value, { kind: 'edit_post', content })) editing.value = false
}
watch(() => route.params.id, () => { rows.value = []; editing.value = false; comment.value = ''; void load() })
onMounted(async () => {
  try {
    const [a, f] = await Promise.all([invoke<DiscussionAccess>('discussion_access'), invoke<SubjectFieldInfo[]>('list_subject_fields')])
    access.value = a; fields.value = f; await load()
    timer = setInterval(() => { if (!busy.value && !editing.value) void load() }, 10000)
  } catch (e) { error.value = String(e); loading.value = false }
})
onBeforeUnmount(() => { generation++; if (timer) clearInterval(timer) })
</script>
<template>
  <div class="mx-auto max-w-6xl">
    <router-link to="/discussions" class="page-back mb-4 inline-flex items-center gap-2 text-xs text-muted-foreground transition-colors hover:text-foreground">← {{ $t('opinions.threads.back') }}</router-link>
    <p v-if="error" role="alert" class="mb-4 rounded-lg bg-error/10 p-3 text-sm text-error">{{ error }}</p>
    <p v-if="loading" class="py-8 text-sm text-muted-foreground">{{ $t('opinions.threads.loading') }}</p>
    <div v-else-if="post" class="lg:grid lg:grid-cols-[minmax(0,1fr)_17rem] lg:gap-6">
    <div class="min-w-0 space-y-4">
    <article class="rounded-xl bg-card shadow-sm">
      <div class="p-4 sm:p-6">
        <ThreadMeta :author="{ ...post.author, did: post.author_did }" :created-at="post.created_at" :topic="topic" :topic-icon="topicInfo?.icon_emoji" :own="post.author_did === access?.actor_did" :edited="post.edited" />
        <h1 class="mt-3 break-words text-xl font-bold leading-snug sm:text-2xl" v-formula-text="post.deleted ? $t('opinions.threads.deletedPost') : post.content?.title" />
        <ThreadComposer v-if="editing && post.content" class="mt-6" :initial="post.content" :busy="busy" @submit="edit" @cancel="editing = false" />
        <template v-else-if="!post.deleted">
          <p class="mt-3 whitespace-pre-wrap break-words text-[15px] leading-7 text-foreground/90" v-formula-text="post.body" />
          <a v-if="post.content?.url" :href="post.content.url" target="_blank" rel="noopener noreferrer" class="mt-4 flex items-center gap-3 rounded-xl border border-border/70 p-2.5 pe-4 transition-colors hover:bg-muted/40">
            <ThreadThumbnail small kind="link" :topic="post.subject_field_id" />
            <span class="min-w-0 flex-1"><span class="block truncate text-sm font-semibold">{{ domain(post.content.url) }}</span><span class="block truncate text-xs text-muted-foreground">{{ post.content.url }}</span></span>
            <span class="hidden shrink-0 text-xs font-medium text-primary sm:inline">{{ $t('opinions.threads.openLink') }} ↗</span><span class="shrink-0 text-primary sm:hidden" aria-hidden="true">↗</span>
          </a>
          <div v-if="post.content?.video_cid" class="my-5 overflow-hidden rounded-lg"><VideoPlayer :content-cid="post.content.video_cid" :title="post.content.title" /></div>
        </template>
        <div class="mt-4 flex flex-wrap items-center gap-2">
          <ThreadVotes v-if="!post.deleted" :score="post.score" :vote="post.my_vote" :disabled="busy" @vote="act(post, { kind: 'vote', value: $event })" />
          <span class="inline-flex items-center gap-1.5 px-2 text-xs font-medium text-muted-foreground"><svg class="h-4 w-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" aria-hidden="true"><path d="M7 17 3 20V7a3 3 0 0 1 3-3h12a3 3 0 0 1 3 3v7a3 3 0 0 1-3 3z" stroke-linejoin="round" /></svg>{{ post.comment_count }}</span>
          <ThreadActions class="ms-auto" :item="post" :owner="post.author_did === access?.actor_did" :can-edit="eligible" :busy="busy" @edit="editing = true" @act="act(post, $event)" />
        </div>
      </div>
    </article>
      <section class="rounded-xl bg-card p-4 shadow-sm sm:p-6">
        <div class="mb-3 flex flex-wrap items-center justify-between gap-3"><h2 class="text-sm font-semibold">{{ $t('opinions.threads.commentsHeading', { count: post.comment_count }, post.comment_count) }}</h2>
          <div v-if="comments.length" class="inline-flex rounded-full bg-muted/60 p-0.5 text-xs font-medium" role="radiogroup" :aria-label="$t('opinions.threads.sort')"><button v-for="[k, l] in sorts" :key="k" type="button" role="radio" :aria-checked="sort === k" class="rounded-full px-3 py-1" :class="sort === k ? 'bg-card shadow-sm' : 'text-muted-foreground'" @click="sort = k">{{ $t(l) }}</button></div></div>
        <form v-if="eligible && (comments.length || writing)" class="mb-2 flex gap-3" @submit.prevent="addComment">
          <span class="mt-1 flex h-7 w-7 shrink-0 items-center justify-center rounded-full bg-primary/15 text-primary" aria-hidden="true"><svg class="h-3.5 w-3.5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="12" cy="8" r="3" /><path d="M5 21v-2a7 7 0 0 1 14 0v2" /></svg></span>
          <div class="min-w-0 flex-1 space-y-2">
            <textarea ref="composer" v-model="comment" maxlength="10000" required :rows="comment ? 3 : 1" :placeholder="comments.length ? $t('opinions.threads.addComment') : $t('opinions.threads.replyTo', { name: authorName })" :aria-label="$t('opinions.threads.commentLabel')" class="input w-full resize-y" style="font-size:.875rem;padding:.5rem .75rem" />
            <div v-if="comment" class="flex flex-wrap items-start justify-between gap-3"><label class="flex max-w-lg items-start gap-2 text-xs leading-relaxed text-muted-foreground"><input v-model="consent" type="checkbox" class="mt-0.5" />{{ $t('opinions.threads.commentDisclosure') }}</label><AppButton type="submit" size="sm" :disabled="busy || !comment.trim() || !consent">{{ $t('opinions.threads.comment') }}</AppButton></div>
          </div>
        </form>
        <p v-else-if="!eligible && !post.deleted" class="mb-5 rounded-lg bg-muted/40 px-3 py-2.5 text-xs leading-relaxed text-muted-foreground">{{ $t(access?.governed_fields.includes(post.subject_field_id) ? 'opinions.threads.gated' : 'opinions.threads.noPolicy') }}</p>
        <ThreadComment v-for="item in comments" :key="item.id" :item="item" :items="rows" :actor="access?.actor_did ?? ''" :eligible="eligible" :busy="busy" :depth="1" :sort="sort" :op-did="post.author_did" @act="act" />
        <EmptyState v-if="!comments.length && !writing" class="!pb-2" illustration="chat" compact :title="$t('opinions.threads.noCommentsTitle')" :description="$t('opinions.threads.noCommentsBody', { name: authorName })">
          <template v-if="eligible" #action><AppButton size="sm" @click="startWriting">{{ $t('opinions.threads.writeComment') }}</AppButton></template>
        </EmptyState>
      </section>
    </div>
    <aside class="mt-4 space-y-4 lg:mt-0">
      <section class="rounded-xl bg-card p-4 shadow-sm">
        <p class="flex items-center gap-2 text-sm font-semibold"><span aria-hidden="true" class="text-lg">{{ topicInfo?.icon_emoji }}</span>{{ topic }}</p>
        <p class="mt-1 text-xs text-muted-foreground">{{ $t('opinions.threads.topicGate', { count: topicInfo?.skill_count ?? 0 }, topicInfo?.skill_count ?? 0) }}</p>
        <details v-if="!post.deleted" class="mt-3 border-t border-border/50 pt-3 text-xs text-muted-foreground"><summary class="cursor-pointer font-medium text-foreground">{{ $t('opinions.threads.whyCanPost', { name: authorName }) }}</summary><p class="mt-2 leading-relaxed">{{ $t('opinions.threads.proofBody') }}</p></details>
      </section>
      <section class="hidden rounded-xl bg-card p-4 shadow-sm lg:block">
        <h2 class="text-sm font-semibold">{{ $t('opinions.threads.moreIn', { topic }) }}</h2>
        <router-link v-for="r in related" :key="r.id" :to="`/discussions/${r.id}`" class="-mx-2 mt-2 block rounded-lg p-2 hover:bg-muted/50"><p class="line-clamp-2 text-sm font-medium">{{ r.content?.title }}</p><p class="mt-0.5 text-xs text-muted-foreground">{{ $t('opinions.threads.commentCount', { count: r.comment_count }, r.comment_count) }} · {{ $t('opinions.threads.voteCount', { count: r.score }, Math.abs(r.score)) }}</p></router-link>
        <p v-if="!related.length" class="mt-2 text-xs text-muted-foreground">{{ $t('opinions.threads.nothingElse') }} <router-link :to="{ path: '/discussions/new', query: { topic: post.subject_field_id } }" class="font-medium text-primary">{{ $t('opinions.threads.create') }}</router-link></p>
      </section>
    </aside>
    </div>
    <EmptyState v-else illustration="search" :title="$t('opinions.threads.notFound')">
      <template #action><AppButton @click="$router.push('/discussions')">{{ $t('opinions.threads.back') }}</AppButton></template>
    </EmptyState>
  </div>
</template>

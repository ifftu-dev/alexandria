<script setup lang="ts">
import { ref, computed, onMounted, onBeforeUnmount, watch } from 'vue'
import { useLocalApi } from '@/composables/useLocalApi'
import ThreadThumbnail from '@/components/opinions/ThreadThumbnail.vue'
import ThreadVotes from '@/components/opinions/ThreadVotes.vue'
import ThreadMeta from '@/components/opinions/ThreadMeta.vue'
import { AppButton, EmptyState } from '@/components/ui'
import type { DiscussionAccess, DiscussionItem, OpinionRow, SubjectFieldInfo } from '@/types'
import { vFormulaText } from '@/utils/formulas'
const { invoke } = useLocalApi()
const threads = ref<DiscussionItem[]>([])
const everything = ref<DiscussionItem[]>([])
const legacy = ref<OpinionRow[]>([])
const fields = ref<SubjectFieldInfo[]>([])
const actor = ref<string | null>(null)
const field = ref('')
const sort = ref('new')
const query = ref('')
const error = ref('')
const loading = ref(true)
const busy = ref(false)
const more = ref(false)
let generation = 0
let timer: ReturnType<typeof setInterval> | undefined
const byId = computed(() => new Map(fields.value.map(f => [f.id, f])))
const counts = computed(() => everything.value.reduce((m, t) => m.set(t.subject_field_id, (m.get(t.subject_field_id) ?? 0) + 1), new Map<string, number>()))
const filteredLegacy = computed(() => legacy.value.filter(p => !field.value || p.subject_field_id === field.value))
const shown = computed(() => {
  const q = query.value.trim().toLowerCase()
  if (!q) return threads.value
  return threads.value.filter(t => [t.content?.title, t.body, t.author.display_name, t.author.username].some(v => v?.toLowerCase().includes(q)))
})
const mine = computed(() => everything.value.filter(t => t.author_did === actor.value))
const nothingAtAll = computed(() => !loading.value && !error.value && !everything.value.length && !legacy.value.length)
const topicName = computed(() => byId.value.get(field.value)?.name ?? '')
const domain = (url: string) => { try { return new URL(url).hostname.replace(/^www\./, '') } catch { return url } }
const sorts = [['new', 'opinions.threads.new'], ['top', 'opinions.threads.top'], ['discussed', 'opinions.threads.discussed']] as const
const busiest = computed(() => [...fields.value].sort((a, b) => (counts.value.get(b.id) ?? 0) - (counts.value.get(a.id) ?? 0)).slice(0, 4))
async function load(append = false) {
  const ticket = ++generation
  try {
    const rows = await invoke<DiscussionItem[]>('list_discussions', { subjectFieldId: field.value || null, sort: sort.value, offset: append ? threads.value.length : 0 })
    if (ticket !== generation) return
    threads.value = append ? [...threads.value, ...rows] : rows
    if (!field.value) everything.value = threads.value
    more.value = rows.length === 200
    error.value = ''
  } catch (e) { if (ticket === generation) error.value = String(e) }
  finally { loading.value = false }
}
async function vote(item: DiscussionItem, value: number) {
  busy.value = true
  try { await invoke('act_on_discussion', { req: { entity_id: item.id, thread_id: item.thread_id, subject_field_id: item.subject_field_id, action: { kind: 'vote', value } } }); await load() }
  catch (e) { error.value = String(e) }
  finally { busy.value = false }
}
watch([field, sort], () => load())
onMounted(async () => {
  try {
    const [f, l, a] = await Promise.all([invoke<SubjectFieldInfo[]>('list_subject_fields'), invoke<OpinionRow[]>('list_opinions'), invoke<DiscussionAccess>('discussion_access').catch(() => null)])
    fields.value = f; legacy.value = l; actor.value = a?.actor_did ?? null
    await load()
    timer = setInterval(() => { if (!busy.value && threads.value.length <= 200) void load() }, 10000)
  } catch (e) { error.value = String(e); loading.value = false }
})
onBeforeUnmount(() => { generation++; if (timer) clearInterval(timer) })
</script>
<template>
  <div class="mx-auto max-w-6xl">
    <header class="mb-4 hidden items-start justify-between gap-3 sm:flex">
      <div class="min-w-0"><h1 class="page-title">{{ $t('opinions.threads.heading') }}</h1><p class="mt-1 hidden text-sm text-muted-foreground sm:block">{{ $t('opinions.threads.intro') }}</p></div>
      <AppButton v-if="!nothingAtAll" size="sm" class="shrink-0" @click="$router.push('/discussions/new')"><svg class="h-4 w-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M12 5v14M5 12h14" stroke-linecap="round" /></svg>{{ $t('opinions.threads.create') }}</AppButton>
    </header>

    <EmptyState v-if="nothingAtAll" class="mt-6" illustration="chat" :title="$t('opinions.threads.noneTitle')" :description="$t('opinions.threads.noneBody')">
      <template #action>
        <AppButton @click="$router.push('/discussions/new')">{{ $t('opinions.threads.create') }}</AppButton>
        <AppButton variant="outline" @click="$router.push('/network')">{{ $t('opinions.threads.checkConnection') }}</AppButton>
      </template>
    </EmptyState>

    <div v-else class="lg:grid lg:grid-cols-[minmax(0,1fr)_17rem] lg:gap-6">
      <div class="min-w-0">
        <div class="mb-3 flex items-center gap-2 sm:gap-3">
          <label class="relative min-w-0 flex-1">
            <span class="sr-only">{{ $t('opinions.threads.search') }}</span>
            <svg class="pointer-events-none absolute start-3 top-1/2 h-4 w-4 -translate-y-1/2 text-muted-foreground" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><circle cx="11" cy="11" r="6.5" /><path d="m20 20-4.2-4.2" stroke-linecap="round" /></svg>
            <input v-model="query" type="search" :placeholder="$t('opinions.threads.search')" class="input w-full text-sm" style="padding:.5rem .75rem .5rem 2.25rem;font-size:.875rem" />
          </label>
          <select v-model="sort" :aria-label="$t('opinions.threads.sort')" class="input shrink-0 sm:hidden" style="width:6.25rem;padding:.5rem 1.5rem .5rem .625rem;font-size:.8125rem"><option v-for="[key, label] in sorts" :key="key" :value="key">{{ $t(label) }}</option></select>
          <button type="button" class="flex h-10 w-10 shrink-0 items-center justify-center rounded-lg bg-primary text-primary-foreground sm:hidden" :aria-label="$t('opinions.threads.create')" @click="$router.push('/discussions/new')"><svg class="h-5 w-5" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M12 5v14M5 12h14" stroke-linecap="round" /></svg></button>
          <div class="hidden shrink-0 rounded-full bg-muted/60 p-1 text-xs font-medium sm:inline-flex" role="radiogroup" :aria-label="$t('opinions.threads.sort')">
            <button v-for="[key, label] in sorts" :key="key" type="button" role="radio" :aria-checked="sort === key" class="rounded-full px-3 py-1.5 transition-colors" :class="sort === key ? 'bg-card text-foreground shadow-sm' : 'text-muted-foreground hover:text-foreground'" @click="sort = key">{{ $t(label) }}</button>
          </div>
        </div>
        <div data-testid="topic-chips" class="no-scrollbar -mx-4 mb-4 flex gap-2 overflow-x-auto px-4 sm:mx-0 sm:flex-wrap sm:px-0" :aria-label="$t('opinions.threads.topic')">
          <button type="button" class="topic-chip" :class="{ on: !field }" :aria-pressed="!field" @click="field = ''">{{ $t('opinions.threads.allTopics') }} <span class="count">{{ everything.length }}</span></button>
          <button v-for="f in fields" :key="f.id" type="button" class="topic-chip" :class="{ on: field === f.id }" :aria-pressed="field === f.id" @click="field = f.id"><span aria-hidden="true">{{ f.icon_emoji }}</span>{{ f.name }} <span class="count">{{ counts.get(f.id) ?? 0 }}</span></button>
        </div>

        <p v-if="error" role="alert" class="mb-4 rounded-xl bg-red-500/10 p-4 text-sm text-error">{{ error }}</p>
        <p v-if="loading" class="p-6 text-muted-foreground">{{ $t('opinions.threads.loading') }}</p>

        <div v-if="shown.length" class="space-y-3">
          <article v-for="item in shown" :key="item.id" class="post-card group relative rounded-xl bg-card p-4 shadow-sm transition-shadow hover:shadow-md sm:grid sm:grid-cols-[auto_minmax(0,1fr)_auto] sm:gap-4 sm:p-5">
            <div class="hidden sm:block"><ThreadVotes vertical :score="item.score" :vote="item.my_vote" :disabled="busy" @vote="vote(item, $event)" /></div>
            <div class="min-w-0">
              <ThreadMeta :author="{ ...item.author, did: item.author_did }" :created-at="item.created_at" :topic="field ? undefined : byId.get(item.subject_field_id)?.name" :topic-icon="byId.get(item.subject_field_id)?.icon_emoji" :own="item.author_did === actor" />
              <router-link :to="`/discussions/${item.id}`" class="mt-2 flex items-start gap-3 sm:block">
                <div class="min-w-0 flex-1">
                  <h2 class="break-words text-[15px] font-semibold leading-snug group-hover:text-primary sm:text-base" v-formula-text="item.content?.title" />
                  <p class="mt-1.5 line-clamp-2 text-sm leading-relaxed text-muted-foreground" v-formula-text.excerpt="item.body" />
                </div>
                <ThreadThumbnail small class="sm:hidden" :cid="item.content?.thumbnail_cid" :kind="item.content?.post_kind" :topic="item.subject_field_id" />
              </router-link>
              <a v-if="item.content?.url" :href="item.content.url" target="_blank" rel="noopener noreferrer" class="mt-2.5 inline-flex max-w-full items-center gap-1.5 rounded-full border border-border/70 px-2.5 py-1 text-xs font-medium text-primary hover:bg-primary/5">
                <svg class="h-3.5 w-3.5 shrink-0" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="m10 14 4-4m-5.5 1.5-2 2a3.5 3.5 0 0 0 5 5l2-2m1-9 2-2a3.5 3.5 0 0 1 5 5l-2 2" stroke-linecap="round" /></svg>
                <span class="truncate">{{ domain(item.content.url) }}</span><span aria-hidden="true">↗</span>
              </a>
              <div class="mt-3 flex items-center gap-2">
                <ThreadVotes class="sm:hidden" :score="item.score" :vote="item.my_vote" :disabled="busy" @vote="vote(item, $event)" />
                <router-link :to="`/discussions/${item.id}`" class="inline-flex items-center gap-1.5 rounded-full px-2.5 py-1.5 text-xs font-medium text-muted-foreground hover:bg-muted/60 hover:text-foreground">
                  <svg class="h-4 w-4" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" aria-hidden="true"><path d="M7 17 3 20V7a3 3 0 0 1 3-3h12a3 3 0 0 1 3 3v7a3 3 0 0 1-3 3z" stroke-linejoin="round" /></svg>
                  {{ $t('opinions.threads.commentCount', { count: item.comment_count }, item.comment_count) }}
                </router-link>
                <span v-if="!item.comment_count" class="rounded-full bg-success/10 px-2 py-0.5 text-[11px] font-medium text-green-700 dark:text-green-400">{{ $t('opinions.threads.beFirst') }}</span>
              </div>
            </div>
            <ThreadThumbnail class="hidden sm:block" :cid="item.content?.thumbnail_cid" :kind="item.content?.post_kind" :topic="item.subject_field_id" />
          </article>
        </div>

        <EmptyState v-else-if="!loading && !error && query.trim()" class="mt-2" illustration="search" compact :title="$t('opinions.threads.searchEmptyTitle', { query: query.trim() })" :description="$t(field ? 'opinions.threads.searchEmptyTopic' : 'opinions.threads.searchEmptyAll')">
          <template #action>
            <AppButton variant="outline" @click="query = ''">{{ $t('opinions.threads.clearSearch') }}</AppButton>
            <AppButton v-if="field" variant="ghost" @click="field = ''">{{ $t('opinions.threads.searchAllTopics') }}</AppButton>
            <AppButton v-else @click="$router.push('/discussions/new')">{{ $t('opinions.threads.askAboutIt') }}</AppButton>
          </template>
        </EmptyState>
        <EmptyState v-else-if="!loading && !error && field" class="mt-2" illustration="chat" compact :title="$t('opinions.threads.topicEmptyTitle', { topic: topicName })" :description="$t('opinions.threads.topicEmptyBody')">
          <template #action>
            <AppButton @click="$router.push({ path: '/discussions/new', query: { topic: field } })">{{ $t('opinions.threads.startInTopic', { topic: topicName }) }}</AppButton>
            <AppButton variant="outline" @click="field = ''">{{ $t('opinions.threads.seeAllTopics') }}</AppButton>
          </template>
        </EmptyState>

        <button v-if="more" class="my-4 text-sm text-primary" @click="load(true)">{{ $t('opinions.threads.loadMore') }}</button>
        <article v-for="item in filteredLegacy" :key="item.id" class="mb-2 rounded-xl bg-card p-4 shadow-sm"><router-link :to="`/discussions/legacy/${item.id}`" class="flex items-center gap-4"><ThreadThumbnail :cid="item.thumbnail_cid" kind="video" :topic="item.subject_field_id" /><div><p class="text-xs text-muted-foreground">{{ byId.get(item.subject_field_id)?.name }}</p><h2 class="font-semibold">{{ item.title }}</h2><p class="mt-1 text-xs text-muted-foreground">{{ $t('opinions.threads.legacy') }}</p></div></router-link></article>
        <p class="mt-5 text-center text-xs text-muted-foreground lg:hidden">{{ $t('opinions.threads.footerNote') }}</p>
      </div>

      <aside class="hidden space-y-4 lg:block">
        <section class="rounded-xl bg-card p-4 shadow-sm">
          <h2 class="text-sm font-semibold">{{ $t('opinions.threads.yourThreads') }}</h2>
          <router-link v-for="t in mine" :key="t.id" :to="`/discussions/${t.id}`" class="mt-3 block rounded-lg p-2 -mx-2 hover:bg-muted/50"><p class="truncate text-sm font-medium">{{ t.content?.title }}</p><p class="mt-0.5 text-xs text-muted-foreground">{{ $t('opinions.threads.commentCount', { count: t.comment_count }, t.comment_count) }}</p></router-link>
          <p v-if="!mine.length" class="mt-2 text-xs text-muted-foreground">{{ $t('opinions.threads.yourThreadsEmpty') }}</p>
        </section>
        <section class="rounded-xl bg-card p-4 shadow-sm">
          <h2 class="text-sm font-semibold">{{ $t('opinions.threads.busiestTopics') }}</h2>
          <button v-for="f in busiest" :key="f.id" type="button" class="mt-2 flex w-full items-center gap-2 rounded-lg px-2 py-1.5 -mx-2 text-sm hover:bg-muted/50" @click="field = f.id"><span aria-hidden="true">{{ f.icon_emoji }}</span><span class="flex-1 truncate text-start">{{ f.name }}</span><span class="text-xs tabular-nums text-muted-foreground">{{ counts.get(f.id) ?? 0 }}</span></button>
        </section>
        <section class="rounded-xl bg-primary/5 p-4 text-xs leading-relaxed text-muted-foreground">
          <h2 class="mb-1 flex items-center gap-1.5 text-sm font-semibold text-foreground"><svg class="h-4 w-4 text-primary" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" aria-hidden="true"><path d="M12 3 5 6v5c0 4.5 3 8.2 7 10 4-1.8 7-5.5 7-10V6z M9 12l2 2 4-4" stroke-linejoin="round" /></svg>{{ $t('opinions.threads.gateTitle') }}</h2>
          {{ $t('opinions.threads.gateShort') }}
        </section>
      </aside>
    </div>
  </div>
</template>
<style scoped>
.topic-chip { display:inline-flex; flex-shrink:0; align-items:center; gap:.375rem; border-radius:999px; padding:.375rem .75rem; font-size:.8125rem; font-weight:500; color:var(--app-muted-foreground); background:var(--app-card); box-shadow:0 0 0 1px color-mix(in srgb, var(--app-border) 70%, transparent); white-space:nowrap; }
.topic-chip:hover { color:var(--app-foreground); }
.topic-chip.on { background:var(--app-primary); color:var(--app-primary-foreground); box-shadow:none; }
.topic-chip .count { font-size:.6875rem; opacity:.7; font-variant-numeric:tabular-nums; }
.no-scrollbar { scrollbar-width:none; }
.no-scrollbar::-webkit-scrollbar { display:none; }
</style>

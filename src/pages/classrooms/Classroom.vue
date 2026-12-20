<script setup lang="ts">
import PresenceDot from '@/components/ui/PresenceDot.vue'
import { usePresence } from '@/composables/usePresence'
import { ref, computed, onMounted, onBeforeUnmount, nextTick, watch, defineComponent, h, type PropType } from 'vue'
import { useI18n } from 'vue-i18n'
import { useRoute, useRouter } from 'vue-router'
import { useClassroom } from '@/composables/useClassroom'
import { useLocalApi } from '@/composables/useLocalApi'
import { useTutoringRoom } from '@/composables/useTutoringRoom'
import ClassroomCover from './ClassroomCover.vue'
import AppButton from '@/components/ui/AppButton.vue'
import AppModal from '@/components/ui/AppModal.vue'
import PersonByline from '@/components/ui/PersonByline.vue'
import { personName } from '@/utils/byline'
import {
  ROLE_PREFERENCE_KEYS,
  normalizeClassroomOverrides,
  useRolePreference,
} from '@/utils/rolePreferences'
import type { ClassroomChannel, ClassroomMember } from '@/types'

// ── Inline sub-components ────────────────────────────────────────────

/** Channel list — shared between desktop sidebar and mobile drawer */
const ChannelList = defineComponent({
  props: {
    channels: { type: Array as PropType<readonly ClassroomChannel[]>, required: true },
    activeChannelId: { type: String, default: undefined },
    canManage: { type: Boolean, default: false },
  },
  emits: ['select', 'add'],
  setup(props, { emit }) {
    const { t } = useI18n()
    return () =>
      h('div', { class: 'flex-1 min-h-0 overflow-y-auto px-2 py-4' }, [
        h('div', { class: 'px-3 mb-1 flex items-center justify-between' }, [
          h('span', { class: 'text-xs font-semibold text-muted-foreground uppercase tracking-wider' }, t('classrooms.channels.heading')),
          props.canManage
            ? h(
                'button',
                {
                  onClick: () => emit('add'),
                  class: 'text-muted-foreground hover:text-foreground transition-colors text-sm leading-none',
                  title: t('classrooms.channels.add'),
                },
                '+',
              )
            : null,
        ]),
        ...props.channels.map((ch) =>
          h(
            'button',
            {
              key: ch.id,
              onClick: () => emit('select', ch.id),
              'aria-current': props.activeChannelId === ch.id ? 'true' : undefined,
              class: [
                'pressable selection-indicator w-full flex items-center gap-2 px-3 py-2 rounded-lg my-1 text-sm text-start [--selection-background:color-mix(in_srgb,var(--app-primary)_10%,transparent)]',
                props.activeChannelId === ch.id
                  ? 'text-primary font-medium'
                  : 'text-muted-foreground hover:bg-muted/50 hover:text-foreground',
              ],
            },
            [
              h('span', { class: 'text-current text-base' }, '#'),
              // WebKit drops :active when a press lands on a clipped descendant.
              h('span', { class: 'truncate pointer-events-none' }, ch.name),
              ch.channel_type === 'announcement'
                ? h('span', { class: 'ms-auto text-xs text-warning-text', title: t('classrooms.channels.announcementBadge') }, '📢')
                : null,
            ],
          ),
        ),
      ])
  },
})

/** Member list — shared between desktop sidebar and mobile drawer */
const MemberList = defineComponent({
  props: {
    members: { type: Array as PropType<readonly ClassroomMember[]>, required: true },
  },
  setup(props) {
    const { t } = useI18n()
    const { presenceFor: dotFor } = usePresence()
    // The member's last seen (or Open now) under their name.
    function presenceLabel(did: string) {
      const dot = dotFor(did, 'members')
      return dot ? h('span', { class: 'ps-[1.875rem] text-[11px] leading-tight text-muted-foreground truncate', 'data-testid': 'presence-label' }, dot.label) : null
    }
    // Each member by name, else @username, else the neutral role label.
    function roleSection(label: string, filtered: readonly ClassroomMember[]) {
      if (filtered.length === 0) return null
      return h('div', { class: 'mb-3' }, [
        h('div', { class: 'text-xs text-muted-foreground mb-2' }, label),
        ...filtered.map((m) =>
          h('div', { key: m.did, class: 'flex min-w-0 flex-col py-1.5' }, [
            h(PersonByline, {
              lead: { did: m.did, display_name: m.display_name, username: m.username ?? null },
              role: m.role === 'owner' ? 'owner' : 'member',
              presence: 'members',
            }),
            presenceLabel(m.did),
          ]),
        ),
      ])
    }
    return () => {
      const all = props.members
      return h('div', { class: 'px-4 py-5' }, [
        h('div', { class: 'text-xs font-semibold text-muted-foreground uppercase tracking-wider mb-2' }, t('classrooms.members.heading')),
        roleSection(t('classrooms.roles.ownerSection'), all.filter((m) => m.role === 'owner')),
        roleSection(t('classrooms.roles.moderatorSection'), all.filter((m) => m.role === 'moderator')),
        roleSection(
          `${t('classrooms.roles.memberSection')} — ${all.filter((m) => m.role === 'member').length}`,
          all.filter((m) => m.role === 'member'),
        ),
      ])
    }
  },
})

// ── Main setup ────────────────────────────────────────────────────────

const route = useRoute()
const router = useRouter()
const { t } = useI18n()
const { presenceFor } = usePresence()
const classroomId = computed(() => route.params.id as string)

const {
  currentClassroom,
  channels,
  members,
  messages,
  joinRequests,
  activeCall,
  removedClassroomId,
  enterClassroom,
  exitClassroom,
  loadMessages,
  sendMessage,
  deleteMessage,
  createChannel,
  startCall,
  joinCall,
  endCall,
} = useClassroom()
const tutoring = useTutoringRoom()

// This profile's DID, which names its own messages and calls.
const myDid = ref<string | null>(null)

const defaultChannelPref = useRolePreference(ROLE_PREFERENCE_KEYS.CLASSROOMS_DEFAULT_CHANNEL_TYPE)
const memberPanelPref = useRolePreference(ROLE_PREFERENCE_KEYS.CLASSROOMS_MEMBER_PANEL_DEFAULT)
const overridesPref = useRolePreference(
  ROLE_PREFERENCE_KEYS.CLASSROOMS_OVERRIDES,
  normalizeClassroomOverrides,
)
const roomOverride = computed(() => overridesPref.value.value[classroomId.value] ?? {})
const preferredChannelType = computed<'text' | 'announcement'>(
  () => roomOverride.value.default_channel_type ?? defaultChannelPref.value.value,
)
const compactMessages = computed(() => Boolean(roomOverride.value.compact_messages))

const activeChannelId = ref<string | null>(null)
const messageInput = ref('')
const inputHeight = ref(40)
const sending = ref(false)
const hasMore = ref(true)
const messageContainer = ref<HTMLElement | null>(null)
const showNewChannel = ref(false)
const newChannelName = ref('')
const newChannelType = ref<'text' | 'announcement'>(preferredChannelType.value)
const showChannelDrawer = ref(false)
const showMembersDrawer = ref(false)

watch(showNewChannel, (open) => {
  if (open) newChannelType.value = preferredChannelType.value
})

const activeChannel = computed(() =>
  channels.value.find((c) => c.id === activeChannelId.value) ?? null,
)

const channelMessages = computed(() =>
  activeChannelId.value ? (messages.value[activeChannelId.value] ?? []) : [],
)

// The oldest message on screen after the last render. A message entering
// before it came from "load earlier" and shows at once; only messages after it
// (new arrivals) rise in. Updated after each render, so while a render inserts
// messages it still names the previous oldest.
let oldestShownId: string | null = null
watch(() => channelMessages.value[0]?.id, (id) => { oldestShownId = id ?? null }, { flush: 'post', immediate: true })

function holdEarlierMessage(el: Element) {
  const node = el as HTMLElement
  const list = channelMessages.value
  const oldest = list.findIndex((m) => m.id === oldestShownId)
  const index = list.findIndex((m) => m.id === node.dataset.classroomMessage)
  if (oldest > -1 && index > -1 && index < oldest) node.dataset.motionInstant = ''
}

function releaseEarlierMessage(el: Element) {
  delete (el as HTMLElement).dataset.motionInstant
}

function canDeleteMessage(senderDid: string): boolean {
  const me = myDid.value
  if (!me) return false
  if (senderDid === me) return true
  const myRole = currentClassroom.value?.my_role
  return myRole === 'owner' || myRole === 'moderator'
}

function selectChannel(id: string) {
  activeChannelId.value = id
  if (!(messages.value[id]?.length)) {
    loadMessages(id)
  }
}

/** A message's sender by name: the stored name, else the member's, else "Member". */
function senderName(senderDid: string, storedName: string | null): string {
  const member = members.value.find((m) => m.did === senderDid)
  return (
    personName({ display_name: storedName ?? member?.display_name, username: member?.username })
    ?? t('common.byline.fallback.member')
  )
}

function senderInitial(senderDid: string, storedName: string | null): string {
  return senderName(senderDid, storedName).replace(/^@/, '').charAt(0).toUpperCase()
}

function formatTime(iso: string): string {
  try {
    return new Date(iso).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })
  } catch {
    return iso
  }
}

async function handleSend() {
  const content = messageInput.value.trim()
  if (!content || !activeChannelId.value || sending.value) return
  sending.value = true
  messageInput.value = ''
  inputHeight.value = 40
  try {
    await sendMessage(activeChannelId.value, content)
    await nextTick()
    scrollToBottom()
  } finally {
    sending.value = false
  }
}

async function handleDeleteMessage(msgId: string) {
  if (!activeChannelId.value) return
  await deleteMessage(msgId, activeChannelId.value)
}

async function loadMore() {
  if (!activeChannelId.value) return
  const firstId = channelMessages.value[0]?.id
  await loadMessages(activeChannelId.value, firstId)
  if (channelMessages.value[0]?.id === firstId) {
    hasMore.value = false
  }
}

function scrollToBottom() {
  if (messageContainer.value) {
    messageContainer.value.scrollTop = messageContainer.value.scrollHeight
  }
}

function adjustHeight(e: Event) {
  const el = e.target as HTMLTextAreaElement
  el.style.height = 'auto'
  el.style.height = Math.min(el.scrollHeight, 120) + 'px'
  inputHeight.value = Math.min(el.scrollHeight, 120)
}

async function handleCreateChannel() {
  if (!newChannelName.value.trim()) return
  await createChannel(classroomId.value, newChannelName.value.trim(), undefined, newChannelType.value)
  newChannelName.value = ''
  newChannelType.value = preferredChannelType.value
  showNewChannel.value = false
}

async function handleStartCall() {
  await startCall(classroomId.value)
}

async function handleJoinCall() {
  if (!activeCall.value) return
  await joinCall(activeCall.value.id)
}

// Ending closes the call for every member, so only its starter, an owner or
// a moderator may do it; anyone can simply leave from the call window.
const canEndCall = computed(() => {
  const call = activeCall.value
  const me = myDid.value
  if (!call || !me) return false
  const role = currentClassroom.value?.my_role
  return call.started_by === me || role === 'owner' || role === 'moderator'
})

async function handleEndCall() {
  const call = activeCall.value
  if (!call) return
  try {
    await endCall(call.id)
    if (tutoring.sessionStatus.value?.session_id === call.id) await tutoring.leaveRoom()
  } catch {
    // The classroom composable keeps the error for the page.
  }
}

// Auto-select first channel when channels load
watch(channels, (chans) => {
  const [firstChannel] = chans
  if (firstChannel && !activeChannelId.value) {
    selectChannel(firstChannel.id)
  }
})

// Scroll to bottom when new messages arrive
watch(channelMessages, () => {
  nextTick(() => scrollToBottom())
})

let view = 0
onMounted(async () => {
  useLocalApi()
    .invoke<string | null>('get_local_did')
    .then((did) => { myDid.value = did })
    .catch(() => { myDid.value = null })
  view = await enterClassroom(classroomId.value)
})

onBeforeUnmount(() => {
  exitClassroom(view)
})

// Removed from this classroom on another device or by its owner.
watch(removedClassroomId, (id) => {
  if (id && id === classroomId.value) void router.replace({ name: 'classrooms' })
})
</script>

<template>
  <div class="h-full min-h-0 flex flex-col lg:flex-row overflow-hidden bg-background">
    <!-- ── Mobile header ─────────────────────────────────────── -->
    <div class="lg:hidden flex items-center gap-2 px-3 py-2 border-b border-border bg-card flex-shrink-0">
      <button @click="showChannelDrawer = true" :aria-label="$t('classrooms.channels.heading')" class="p-2.5 rounded-lg text-muted-foreground hover:bg-muted/50 transition-colors">
        <svg class="w-5 h-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75">
          <path stroke-linecap="round" stroke-linejoin="round" d="M3.75 6.75h16.5M3.75 12h16.5m-16.5 5.25h16.5" />
        </svg>
      </button>
      <div class="flex-1 min-w-0">
        <div class="text-base font-semibold text-foreground truncate">
          {{ currentClassroom?.name ?? $t('classrooms.common.loading') }}
        </div>
        <div v-if="activeChannel" class="text-xs text-muted-foreground truncate">
          # {{ activeChannel.name }}
        </div>
      </div>
      <button @click="showMembersDrawer = true" :aria-label="$t('classrooms.members.heading')" class="p-2.5 rounded-lg text-muted-foreground hover:bg-muted/50 transition-colors">
        <svg class="w-5 h-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75">
          <path stroke-linecap="round" stroke-linejoin="round" d="M15 19.128a9.38 9.38 0 002.625.372 9.337 9.337 0 004.121-.952 4.125 4.125 0 00-7.533-2.493M15 19.128v-.003c0-1.113-.285-2.16-.786-3.07M15 19.128v.106A12.318 12.318 0 018.624 21c-2.331 0-4.512-.645-6.374-1.766l-.001-.109a6.375 6.375 0 0111.964-3.07M12 6.375a3.375 3.375 0 11-6.75 0 3.375 3.375 0 016.75 0zm8.25 2.25a2.625 2.625 0 11-5.25 0 2.625 2.625 0 015.25 0z" />
        </svg>
      </button>
    </div>

    <!-- ── Left sidebar: channels (desktop) ──────────────────── -->
    <div class="hidden lg:flex w-56 xl:w-64 min-h-0 flex-shrink-0 flex-col bg-card/30 border-e border-border">
      <ClassroomCover :room="currentClassroom?.name ?? classroomId" class="shrink-0" />
      <RouterLink :to="{ name: 'classrooms' }" class="px-4 mt-4 text-xs text-primary hover:underline">
        <span aria-hidden="true" class="inline-block rtl:rotate-180">←</span> {{ $t('classrooms.index.title') }}
      </RouterLink>
      <div class="px-4 pt-2 pb-4 border-b border-border flex items-start justify-between gap-2">
        <div class="flex items-center gap-2 min-w-0">
          <span class="line-clamp-3 text-foreground text-xl leading-snug [font-family:Georgia,serif] break-words">
            {{ currentClassroom?.icon_emoji }}
            {{ currentClassroom?.name ?? $t('classrooms.common.loading') }}
          </span>
        </div>
        <RouterLink
          v-if="currentClassroom?.my_role === 'owner' || currentClassroom?.my_role === 'moderator'"
          :to="{ name: 'classroom-settings', params: { id: classroomId } }"
          class="text-muted-foreground hover:text-foreground transition-colors text-sm"
          :title="$t('classrooms.nav.settings')"
        >
          <svg class="w-4 h-4" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75">
            <path stroke-linecap="round" stroke-linejoin="round" d="M9.594 3.94c.09-.542.56-.94 1.11-.94h2.593c.55 0 1.02.398 1.11.94l.213 1.281c.063.374.313.686.645.87.074.04.147.083.22.127.325.196.72.257 1.075.124l1.217-.456a1.125 1.125 0 011.37.49l1.296 2.247a1.125 1.125 0 01-.26 1.431l-1.003.827c-.293.241-.438.613-.43.992a7.723 7.723 0 010 .255c-.008.378.137.75.43.991l1.004.827c.424.35.534.955.26 1.43l-1.298 2.247a1.125 1.125 0 01-1.369.491l-1.217-.456c-.355-.133-.75-.072-1.076.124a6.47 6.47 0 01-.22.128c-.331.183-.581.495-.644.869l-.213 1.281c-.09.543-.56.94-1.11.94h-2.594c-.55 0-1.019-.398-1.11-.94l-.213-1.281c-.062-.374-.312-.686-.644-.87a6.52 6.52 0 01-.22-.127c-.325-.196-.72-.257-1.076-.124l-1.217.456a1.125 1.125 0 01-1.369-.49l-1.297-2.247a1.125 1.125 0 01.26-1.431l1.004-.827c.292-.24.437-.613.43-.991a6.932 6.932 0 010-.255c.007-.38-.138-.751-.43-.992l-1.004-.827a1.125 1.125 0 01-.26-1.43l1.297-2.247a1.125 1.125 0 011.37-.491l1.216.456c.356.133.751.072 1.076-.124.072-.044.146-.086.22-.128.332-.183.582-.495.644-.869l.214-1.28z" />
            <path stroke-linecap="round" stroke-linejoin="round" d="M15 12a3 3 0 11-6 0 3 3 0 016 0z" />
          </svg>
        </RouterLink>
      </div>

      <!-- Active call banner -->
      <div
        v-if="activeCall"
        class="mx-3 mt-3 p-2 bg-success/10 border border-success/30 rounded-lg"
      >
        <div class="text-xs text-success-text font-medium mb-1">{{ $t('classrooms.call.active') }}</div>
        <AppButton variant="primary" size="xs" class="w-full" @click="handleJoinCall">
          {{ $t('classrooms.call.join') }}
        </AppButton>
        <AppButton v-if="canEndCall" variant="outline" size="xs" class="mt-1 w-full" data-testid="classroom-end-call" @click="handleEndCall">
          {{ $t('classrooms.call.end') }}
        </AppButton>
      </div>

      <ChannelList
        :channels="channels"
        :active-channel-id="activeChannelId ?? undefined"
        :can-manage="currentClassroom?.my_role === 'owner' || currentClassroom?.my_role === 'moderator'"
        @select="selectChannel"
        @add="showNewChannel = true"
      />

      <!-- Members count -->
      <div class="px-4 py-3 border-t border-border text-xs text-muted-foreground">
        {{ $t('classrooms.members.count', { count: members.length }, members.length) }}
        <RouterLink
          v-if="currentClassroom?.my_role === 'owner' || currentClassroom?.my_role === 'moderator'"
          :to="{ name: 'classroom-requests', params: { id: classroomId } }"
          class="ms-2 text-primary hover:text-primary/80"
        >
          {{ $t('classrooms.requests.link') }}{{ joinRequests.length > 0 ? ` (${joinRequests.length})` : '' }}
        </RouterLink>
      </div>
    </div>

    <!-- ── Main content: messages ─────────────────────────────── -->
    <div class="flex-1 flex flex-col min-w-0 min-h-0">
      <!-- Channel header (desktop) -->
      <div class="hidden lg:flex min-h-16 px-5 py-3 border-b border-border bg-card/30 items-center justify-between gap-3 flex-shrink-0">
        <div class="flex min-w-0 items-center gap-2">
          <span class="text-primary text-xl font-medium">#</span>
          <span class="font-semibold text-foreground truncate">{{ activeChannel?.name ?? $t('classrooms.channels.selectShort') }}</span>
          <span v-if="activeChannel?.description" class="hidden xl:inline truncate text-sm text-muted-foreground">
            · {{ activeChannel.description }}
          </span>
        </div>
        <div class="flex shrink-0 items-center gap-2">
          <button class="xl:hidden rounded-lg p-2 text-sm text-muted-foreground" @click="showMembersDrawer = true">{{ $t('classrooms.members.heading') }}</button>
          <AppButton
            v-if="activeCall === null && currentClassroom"
            variant="outline"
            size="xs"
            @click="handleStartCall"
          >
            {{ $t('classrooms.call.start') }}
          </AppButton>
        </div>
      </div>

      <!-- Messages -->
      <div ref="messageContainer" class="flex-1 min-h-0 overflow-y-auto px-4 sm:px-7 py-5 space-y-3">
        <div v-if="!activeChannelId" class="flex items-center justify-center h-full text-muted-foreground text-sm">
          {{ $t('classrooms.channels.selectToChat') }}
        </div>

        <div v-else-if="channelMessages.length === 0" class="flex items-center justify-center h-full">
          <div class="max-w-sm px-6 text-center">
            <ClassroomCover :room="currentClassroom?.name ?? classroomId" class="rounded-xl mb-4" />
            <h2 class="font-semibold mb-2 break-words"># {{ activeChannel?.name }}</h2>
            <p class="text-sm text-muted-foreground">{{ $t('classrooms.messages.empty') }}</p>
          </div>
        </div>

        <template v-else>
          <!-- Load more -->
          <button
            v-if="hasMore"
            @click="loadMore"
            class="w-full text-xs text-primary hover:text-primary/80 py-2 transition-colors"
          >
            {{ $t('classrooms.messages.loadMore') }}
          </button>

          <!-- New messages rise in (full motion only); a channel's history,
               earlier messages and another channel show at once. Sending
               never waits. -->
          <TransitionGroup
            :key="activeChannelId ?? ''"
            name="motion-rise"
            @before-enter="holdEarlierMessage"
            @after-enter="releaseEarlierMessage"
            @enter-cancelled="releaseEarlierMessage"
          >
          <div
            v-for="msg in channelMessages"
            :key="msg.id"
            :data-classroom-message="msg.id"
            class="classroom-message flex gap-3 group hover:bg-muted/50 rounded px-2 -mx-2"
            :class="compactMessages ? 'py-0.5' : 'py-1'"
          >
            <!-- Avatar -->
            <div class="relative w-8 h-8 rounded-full bg-primary/15 flex items-center justify-center text-sm font-semibold text-primary-text flex-shrink-0 mt-0.5">
              {{ senderInitial(msg.sender_did, msg.sender_name) }}
              <PresenceDot v-if="presenceFor(msg.sender_did, 'chat')" :state="presenceFor(msg.sender_did, 'chat')!" size="sm" style="--presence-ring: var(--app-background)" />
            </div>

            <div class="flex-1 min-w-0">
              <div class="flex items-baseline gap-2 mb-0.5">
                <span class="text-sm font-semibold text-foreground truncate">
                  {{ senderName(msg.sender_did, msg.sender_name) }}
                </span>
                <span class="shrink-0 text-xs text-muted-foreground">{{ formatTime(msg.sent_at) }}</span>
              </div>
              <p v-if="!msg.deleted" class="text-sm leading-relaxed text-foreground/90 whitespace-pre-wrap break-words">{{ msg.content }}</p>
              <p v-else class="text-sm text-muted-foreground italic">{{ $t('classrooms.messages.deleted') }}</p>
            </div>

            <!-- Delete button -->
            <button
              v-if="!msg.deleted && canDeleteMessage(msg.sender_did)"
              @click="handleDeleteMessage(msg.id)"
              :aria-label="$t('common.actions.delete')"
              class="self-start p-2 opacity-70 lg:opacity-0 group-hover:opacity-100 focus-visible:opacity-100 text-muted-foreground hover:text-destructive text-xs transition-all"
            >
              <svg class="w-4 h-4" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.75">
                <path stroke-linecap="round" stroke-linejoin="round" d="M14.74 9l-.346 9m-4.788 0L9.26 9m9.968-3.21c.342.052.682.107 1.022.166m-1.022-.165L18.16 19.673a2.25 2.25 0 01-2.244 2.077H8.084a2.25 2.25 0 01-2.244-2.077L4.772 5.79m14.456 0a48.108 48.108 0 00-3.478-.397m-12 .562c.34-.059.68-.114 1.022-.165m0 0a48.11 48.11 0 013.478-.397m7.5 0v-.916c0-1.18-.91-2.164-2.09-2.201a51.964 51.964 0 00-3.32 0c-1.18.037-2.09 1.022-2.09 2.201v.916m7.5 0a48.667 48.667 0 00-7.5 0" />
              </svg>
            </button>
          </div>
          </TransitionGroup>
        </template>
      </div>

      <!-- Message input -->
      <div v-if="activeChannelId" class="border-t border-border px-3 sm:px-6 py-3 flex-shrink-0">
        <div class="flex gap-2 items-end bg-card rounded-2xl border border-border p-2 focus-within:border-primary">
          <textarea
            v-model="messageInput"
            @keydown.enter.exact.prevent="handleSend"
            :placeholder="$t('classrooms.messages.inputPlaceholder', { channel: activeChannel?.name ?? $t('classrooms.channels.fallbackName') })"
            rows="1"
            class="flex-1 min-w-0 px-2 py-2 bg-transparent rounded-lg text-foreground placeholder-muted-foreground text-base lg:text-sm focus:outline-none resize-none"
            :style="{ height: inputHeight + 'px' }"
            @input="adjustHeight"
          />
          <AppButton
            variant="primary"
            size="sm"
            :disabled="!messageInput.trim() || sending"
            @click="handleSend"
          >
            {{ $t('classrooms.messages.send') }}
          </AppButton>
        </div>
        <div class="hidden lg:block text-xs text-muted-foreground mt-2">{{ $t('classrooms.messages.inputHint') }}</div>
      </div>
    </div>

    <!-- ── Right sidebar: members (desktop) ──────────────────── -->
    <div
      v-if="memberPanelPref.value.value"
      data-testid="classroom-desktop-members"
      class="hidden xl:block w-52 flex-shrink-0 bg-card/30 border-s border-border overflow-y-auto"
    >
      <MemberList :members="members" />
    </div>

    <!-- ── Mobile channel drawer ─────────────────────────────── -->
    <Teleport to="body">
      <Transition
        enter-active-class="transition duration-(--duration-base) ease-out"
        enter-from-class="opacity-0"
        enter-to-class="opacity-100"
        leave-active-class="transition duration-(--duration-fast) ease-in"
        leave-from-class="opacity-100"
        leave-to-class="opacity-0"
      >
        <div v-if="showChannelDrawer" class="lg:hidden fixed inset-0 z-40" @click.self="showChannelDrawer = false">
          <div class="absolute inset-0 bg-black/50" @click="showChannelDrawer = false" />
          <Transition
            enter-active-class="transition duration-(--duration-base) ease-out"
            enter-from-class="-translate-x-full"
            enter-to-class="translate-x-0"
            leave-active-class="transition duration-(--duration-fast) ease-in"
            leave-from-class="translate-x-0"
            leave-to-class="-translate-x-full"
            appear
          >
            <div class="absolute inset-y-0 start-0 w-72 bg-card border-e border-border flex flex-col safe-area-top safe-area-bottom">
              <!-- Header -->
              <div class="min-h-16 px-4 py-3 border-b border-border flex items-center justify-between gap-2">
                <div class="flex items-center gap-2 min-w-0">
                  <span class="text-lg">{{ currentClassroom?.icon_emoji ?? '🏫' }}</span>
                  <span class="font-semibold text-foreground text-sm truncate">
                    {{ currentClassroom?.name ?? $t('classrooms.common.loading') }}
                  </span>
                </div>
                <button :aria-label="$t('common.actions.close')" @click="showChannelDrawer = false" class="p-2 text-muted-foreground hover:text-foreground">
                  <svg class="w-5 h-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                    <path stroke-linecap="round" stroke-linejoin="round" d="M6 18L18 6M6 6l12 12" />
                  </svg>
                </button>
              </div>

              <!-- Active call banner (mobile) -->
              <div
                v-if="activeCall"
                class="mx-3 mt-3 p-2 bg-success/10 border border-success/30 rounded-lg"
              >
                <div class="text-xs text-success-text font-medium mb-1">🎙 {{ $t('classrooms.call.active') }}</div>
                <AppButton variant="primary" size="xs" class="w-full" @click="handleJoinCall(); showChannelDrawer = false">
                  {{ $t('classrooms.call.join') }}
                </AppButton>
                <AppButton v-if="canEndCall" variant="outline" size="xs" class="mt-1 w-full" @click="handleEndCall(); showChannelDrawer = false">
                  {{ $t('classrooms.call.end') }}
                </AppButton>
              </div>

              <AppButton v-if="!activeCall && currentClassroom" variant="outline" size="sm" class="mx-3 mt-3" @click="handleStartCall(); showChannelDrawer = false">
                {{ $t('classrooms.call.start') }}
              </AppButton>

              <ChannelList
                :channels="channels"
                :active-channel-id="activeChannelId ?? undefined"
                :can-manage="currentClassroom?.my_role === 'owner' || currentClassroom?.my_role === 'moderator'"
                @select="(id: string) => { selectChannel(id); showChannelDrawer = false }"
                @add="showNewChannel = true; showChannelDrawer = false"
              />

              <!-- Footer -->
              <div class="px-4 py-3 border-t border-border text-xs text-muted-foreground">
                {{ $t('classrooms.members.count', { count: members.length }, members.length) }}
                <RouterLink
                  v-if="currentClassroom?.my_role === 'owner' || currentClassroom?.my_role === 'moderator'"
                  :to="{ name: 'classroom-settings', params: { id: classroomId } }"
                  class="ms-2 text-primary hover:text-primary/80"
                  @click="showChannelDrawer = false"
                >
                  {{ $t('classrooms.nav.settings') }}
                </RouterLink>
              </div>
            </div>
          </Transition>
        </div>
      </Transition>
    </Teleport>

    <!-- ── Mobile members drawer ─────────────────────────────── -->
    <Teleport to="body">
      <Transition
        enter-active-class="transition duration-(--duration-base) ease-out"
        enter-from-class="opacity-0"
        enter-to-class="opacity-100"
        leave-active-class="transition duration-(--duration-fast) ease-in"
        leave-from-class="opacity-100"
        leave-to-class="opacity-0"
      >
        <div v-if="showMembersDrawer" class="xl:hidden fixed inset-0 z-40" @click.self="showMembersDrawer = false">
          <div class="absolute inset-0 bg-black/50" @click="showMembersDrawer = false" />
          <Transition
            enter-active-class="transition duration-(--duration-base) ease-out"
            enter-from-class="translate-x-full"
            enter-to-class="translate-x-0"
            leave-active-class="transition duration-(--duration-fast) ease-in"
            leave-from-class="translate-x-0"
            leave-to-class="translate-x-full"
            appear
          >
            <div data-testid="classroom-members-drawer" class="absolute inset-y-0 end-0 w-72 bg-card border-s border-border safe-area-top safe-area-bottom overflow-y-auto">
              <div class="min-h-16 px-4 py-3 border-b border-border flex items-center justify-between gap-2">
                <span class="font-semibold text-foreground text-sm">{{ $t('classrooms.members.heading') }}</span>
                <button :aria-label="$t('common.actions.close')" @click="showMembersDrawer = false" class="p-2 text-muted-foreground hover:text-foreground">
                  <svg class="w-5 h-5" fill="none" viewBox="0 0 24 24" stroke="currentColor" stroke-width="2">
                    <path stroke-linecap="round" stroke-linejoin="round" d="M6 18L18 6M6 6l12 12" />
                  </svg>
                </button>
              </div>
              <MemberList :members="members" />
            </div>
          </Transition>
        </div>
      </Transition>
    </Teleport>

    <!-- ── New channel modal ─────────────────────────────────── -->
    <AppModal :open="showNewChannel" @close="showNewChannel = false" :title="$t('classrooms.channels.createTitle')">
      <div class="space-y-3">
        <input
          v-model="newChannelName"
          type="text"
          :placeholder="$t('classrooms.channels.namePlaceholder')"
          class="w-full px-3 py-2 bg-muted border border-border rounded-lg text-foreground placeholder-muted-foreground text-sm focus:outline-none focus:border-primary"
        />
        <select
          v-model="newChannelType"
          class="w-full px-3 py-2 bg-muted border border-border rounded-lg text-foreground text-sm focus:outline-none focus:border-primary"
        >
          <option value="text">{{ $t('classrooms.channels.typeText') }}</option>
          <option value="announcement">{{ $t('classrooms.channels.typeAnnouncement') }}</option>
        </select>
      </div>
      <template #footer>
        <div class="flex gap-3">
          <AppButton variant="secondary" class="flex-1" @click="showNewChannel = false">
            {{ $t('common.actions.cancel') }}
          </AppButton>
          <AppButton
            variant="primary"
            class="flex-1"
            :disabled="!newChannelName.trim()"
            @click="handleCreateChannel"
          >
            {{ $t('classrooms.actions.create') }}
          </AppButton>
        </div>
      </template>
    </AppModal>
  </div>
</template>

<style scoped>
/* Earlier messages skip the motion-rise entry (see holdEarlierMessage). */
.classroom-message[data-motion-instant].motion-rise-enter-active { transition: none; }
.classroom-message[data-motion-instant].motion-rise-enter-from { opacity: 1; translate: none; }
</style>

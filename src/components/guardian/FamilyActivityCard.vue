<script setup lang="ts">
import { computed, ref } from 'vue'
import NotebookCover from './NotebookCover.vue'
import { useI18n } from 'vue-i18n'
import { AppButton } from '@/components/ui'
import { useFamilyPlanner } from '@/composables/useFamilyPlanner'
import type { FamilyActivity, PlannerChild } from '@/types'

const props = defineProps<{ activity: FamilyActivity; members: ReadonlyMap<string, PlannerChild> }>()
const { save, saving } = useFamilyPlanner()
const { t } = useI18n()
function coverLabel(child: PlannerChild) {
  const artwork = child.cover_image ? child.cover_story || t('guardian.notebook.artwork')
    : t('guardian.notebook.' + (child.cover_preset === 'paper_fox' ? 'fox' : child.cover_preset))
  return artwork + ' · ' + t('guardian.notebook.' + child.chart_pattern)
}
const openRoles = computed(() => props.activity.participants.filter((p) => p.completion_state === 'open'))
const swapWith = ref<Record<string, string>>({})
</script>

<template>
  <article class="card min-w-0 space-y-4 p-4">
    <header class="flex flex-wrap items-start justify-between gap-3">
      <div class="min-w-0">
        <p class="text-sm text-muted-foreground">
          <time :datetime="activity.scheduled_day">{{ activity.scheduled_day }}</time> ·
          {{ $t('guardian.planner.minutes', { n: activity.duration_minutes }) }}
        </p>
        <h3 class="break-words text-lg font-semibold">{{ activity.title }}</h3>
        <span class="text-sm">{{ $t(`guardian.planner.${activity.status}`) }}</span>
      </div>
      <AppButton
        v-if="activity.status !== 'ended'"
        size="sm"
        :disabled="saving"
        @click="save({ kind: activity.status === 'planned' ? 'start' : 'end', activity_id: activity.id })"
      >
        {{ activity.status === 'planned' ? $t('guardian.planner.start') : $t('guardian.planner.end') }}
      </AppButton>
    </header>
    <div v-if="activity.materials.length">
      <p class="text-sm font-medium">{{ $t('guardian.planner.materials') }}</p>
      <ul class="list-inside list-disc break-words text-sm">
        <li v-for="(item, i) in activity.materials" :key="i">{{ item }}</li>
      </ul>
    </div>
    <div class="grid grid-cols-1 gap-3 md:grid-cols-2">
      <section
        v-for="p in activity.participants"
        :key="p.child_key"
        data-planner-role
        class="min-w-0 space-y-2 rounded-lg border border-border p-3 break-words"
        :data-accent="members.get(p.child_key)?.accent_color"
        :data-pattern="members.get(p.child_key)?.chart_pattern"
      >
        <div class="flex items-center gap-2">
          <span v-if="members.get(p.child_key)" role="img" :aria-label="coverLabel(members.get(p.child_key)!)">
            <NotebookCover :cover="members.get(p.child_key)" class="!w-10 align-middle" />
          </span>
          <h4 class="font-semibold">{{ members.get(p.child_key)?.display_name }}</h4>
        </div>
        <p class="font-medium">{{ p.role_title }}</p>
        <p v-if="p.role_prompt" class="text-sm">{{ p.role_prompt }}</p>
        <p class="text-sm">{{ $t(`guardian.planner.${p.completion_state}`) }}</p>
        <p v-if="p.learner_response" class="text-sm">
          {{ $t('guardian.planner.learnerWords') }} · {{ $t(`guardian.planner.${p.learner_response}`) }}
        </p>
        <blockquote v-if="p.learner_note" class="border-s-2 border-border ps-2">
          {{ p.learner_note }}
        </blockquote>
        <div
          v-if="activity.status !== 'planned' && p.completion_state !== 'finished'"
          class="flex flex-wrap gap-2"
        >
          <AppButton
            v-if="p.completion_state === 'come_back_later'"
            size="sm"
            :disabled="saving"
            @click="save({ kind: 'resume', activity_id: activity.id, child_key: p.child_key })"
            >{{ $t('guardian.planner.resume') }}</AppButton
          >
          <template v-else>
            <AppButton
              size="sm"
              variant="outline"
              :disabled="saving"
              @click="save({ kind: 'finish', activity_id: activity.id, child_key: p.child_key })"
              >{{ $t('guardian.planner.finish') }}</AppButton
            >
          </template>
        </div>
        <div
          v-if="activity.status !== 'ended' && p.completion_state === 'open' && openRoles.length > 1"
          class="flex flex-wrap items-end gap-2"
        >
          <label class="min-w-0 text-sm"
            >{{ $t('guardian.planner.swapWith') }}
            <select v-model="swapWith[p.child_key]" class="input">
              <option
                v-for="sibling in openRoles.filter((role) => role.child_key !== p.child_key)"
                :key="sibling.child_key"
                :value="sibling.child_key"
              >
                {{ members.get(sibling.child_key)?.display_name }}
              </option>
            </select>
          </label>
          <AppButton
            size="sm"
            variant="ghost"
            :disabled="saving || !swapWith[p.child_key]"
            @click="
              save({
                kind: 'swap',
                activity_id: activity.id,
                first: p.child_key,
                second: swapWith[p.child_key]!,
              })
            "
            >{{ $t('guardian.planner.swap') }}</AppButton
          >
        </div>
      </section>
    </div>
  </article>
</template>

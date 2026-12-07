<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { AppButton } from '@/components/ui'
import { useFamilyPlanner } from '@/composables/useFamilyPlanner'
import FamilyPlannerJournal from './FamilyPlannerJournal.vue'
import FamilyActivityForm from './FamilyActivityForm.vue'
import FamilyActivityCard from './FamilyActivityCard.vue'

const { week, load, saving, failed } = useFamilyPlanner()
function localDay(date: Date) {
  return [
    date.getFullYear(),
    String(date.getMonth() + 1).padStart(2, '0'),
    String(date.getDate()).padStart(2, '0'),
  ].join('-')
}
function moveDay(day: string, delta: number) {
  const date = new Date(day + 'T12:00:00')
  date.setDate(date.getDate() + delta)
  return localDay(date)
}
const today = new Date()
const start = ref(moveDay(localDay(today), -((today.getDay() + 6) % 7)))
const end = computed(() => moveDay(start.value, 6))
const defaultDay = computed(() => {
  const day = localDay(today)
  return day >= start.value && day <= end.value ? day : start.value
})
watch(start, (day) => void load(day), { immediate: true })
const members = computed(() => new Map(week.value?.children.map((c) => [c.child_key, c])))
</script>

<template>
  <div class="space-y-5" :aria-busy="saving">
    <header class="flex flex-wrap items-center gap-3">
      <h2 class="me-auto text-xl font-semibold">{{ $t('guardian.planner.title') }}</h2>
      <AppButton size="sm" variant="outline" :disabled="saving" @click="start = moveDay(start, -7)">{{
        $t('guardian.planner.previous')
      }}</AppButton>
      <time :datetime="start">{{ start }}</time>
      <AppButton size="sm" variant="outline" :disabled="saving" @click="start = moveDay(start, 7)">{{
        $t('guardian.planner.next')
      }}</AppButton>
    </header>
    <div v-if="failed" role="alert">
      {{ $t('guardian.planner.error') }}
      <AppButton size="sm" variant="outline" @click="load(start)">{{ $t('common.actions.retry') }}</AppButton>
    </div>
    <template v-if="week">
      <section class="card space-y-3 p-4">
        <h3 class="font-semibold">{{ $t('guardian.planner.weekMinutes', { n: week.duration_minutes }) }}</h3>
        <div v-for="activity in week.activities" :key="activity.id" class="space-y-1">
          <div class="flex flex-wrap justify-between gap-2 text-sm">
            <span>{{ activity.title }}</span
            ><span>{{ $t('guardian.planner.minutes', { n: activity.duration_minutes }) }}</span>
          </div>
          <div class="rounded-sm bg-muted" aria-hidden="true">
            <div
              class="flex flex-col overflow-hidden rounded-sm"
              :style="{
                width:
                  (week.duration_minutes ? (activity.duration_minutes / week.duration_minutes) * 100 : 0) +
                  '%',
              }"
            >
              <span
                v-for="p in activity.participants"
                :key="p.child_key"
                class="flex-1"
                :data-accent="members.get(p.child_key)?.accent_color"
                :data-pattern="members.get(p.child_key)?.chart_pattern"
              >
                <span class="notebook-pattern block h-2" />
              </span>
            </div>
          </div>
          <p class="text-xs text-muted-foreground">
            {{ activity.participants.map((p) => members.get(p.child_key)?.display_name).join(', ') }}
          </p>
        </div>
      </section>
      <p v-if="!week.children.length">{{ $t('guardian.planner.noChildren') }}</p>
      <FamilyActivityForm
        v-else
        :key="'plan-' + start"
        :children="week.children"
        :start="start"
        :end="end"
        :default-day="defaultDay"
      />
      <FamilyActivityCard
        v-for="activity in week.activities"
        :key="activity.id"
        :activity="activity"
        :members="members"
      />
      <section v-if="week.carry_over.length" class="space-y-3">
        <h3 class="font-semibold">{{ $t('guardian.planner.carryOver') }}</h3>
        <FamilyActivityCard
          v-for="activity in week.carry_over"
          :key="activity.id"
          :activity="activity"
          :members="members"
        />
      </section>
      <FamilyPlannerJournal
        v-if="week.children.length"
        :key="'journal-' + start"
        :start="start"
        :end="end"
        :default-day="defaultDay"
      />
    </template>
    <p v-else-if="!failed" role="status">{{ $t('common.actions.loading') }}</p>
  </div>
</template>

<script setup lang="ts">
defineEmits<{
  click: []
}>()
</script>

<template>
  <button
    type="button"
    class="add-folio-tile group cursor-pointer flex flex-col items-center justify-center gap-3 p-4 rounded-2xl border-2 border-dashed border-border bg-card/40 transition-all duration-fast hover:-translate-y-1 hover:border-primary hover:bg-card/70 active:scale-100 focus:outline-none focus-visible:ring-2 focus-visible:ring-primary focus-visible:ring-offset-2 focus-visible:ring-offset-background"
    @click="$emit('click')"
  >
    <div
      class="w-12 h-12 rounded-full border border-border/80 bg-background/80 flex items-center justify-center text-2xl text-muted-foreground group-hover:border-primary group-hover:text-primary transition-colors"
    >
      +
    </div>
    <div class="text-center">
      <div class="font-medium text-sm text-foreground">{{ $t('profile.add.title') }}</div>
      <div class="text-xs text-muted-foreground mt-0.5">{{ $t('profile.add.subtitle') }}</div>
    </div>
  </button>
</template>

<style scoped>
.add-folio-tile {
  width: 156px;
  height: 184px;
}
</style>

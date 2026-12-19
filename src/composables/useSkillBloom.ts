import { computed } from 'vue'
import { useSkillAtlas } from '@/composables/useSkillAtlas'
import { bloomRank } from '@/utils/bloom'
import type { AtlasNode } from '@/utils/skillAtlas'

/**
 * Per-skill Bloom ranks for `BloomSteps`, read from the shared atlas snapshot
 * so every surface agrees with the skill graph: `earned` is the highest rank
 * the learner's credentials evidence, `aim` the level the skill itself sets.
 */
export function useSkillBloom() {
  const atlas = useSkillAtlas()
  void atlas.ensureLoaded()
  const nodes = computed(() => new Map<string, AtlasNode>(atlas.model.value?.nodes.map(node => [node.skill.id, node]) ?? []))
  const node = (id: string | null | undefined) => (id ? nodes.value.get(id) : undefined)
  return {
    earned: (id: string | null | undefined): number | null => node(id)?.earnedBloom?.rank ?? null,
    aim: (id: string | null | undefined): number | null => {
      const skill = node(id)?.skill
      return skill ? bloomRank(skill.bloom_level) : null
    },
    /** Whether the atlas knows this skill; unknown skills show no steps. */
    known: (id: string | null | undefined): boolean => node(id) !== undefined,
    name: (id: string | null | undefined): string | null => node(id)?.skill.name ?? null,
  }
}

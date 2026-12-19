import { ref, watch, type Ref } from 'vue'
import { useLocalApi } from '@/composables/useLocalApi'

// Content id → object URL, shared by every cover on screen for the session.
const urls = new Map<string, string>()

/**
 * The object URL of an image cover stored by content id, or null while it
 * loads or when it cannot be found. Nothing loads while `cid` is null.
 */
export function useCoverImage(cid: Ref<string | null | undefined>): Ref<string | null> {
  const { invoke } = useLocalApi()
  const url = ref<string | null>(null)
  watch(cid, async (id) => {
    url.value = id ? urls.get(id) ?? null : null
    if (!id || url.value) return
    try {
      const bytes = await invoke<number[]>('content_resolve_bytes', { identifier: id })
      const made = URL.createObjectURL(new Blob([new Uint8Array(bytes)], { type: 'image/png' }))
      urls.set(id, made)
      if (cid.value === id) url.value = made
    } catch {
      // No image: the caller shows its fallback.
    }
  }, { immediate: true })
  return url
}

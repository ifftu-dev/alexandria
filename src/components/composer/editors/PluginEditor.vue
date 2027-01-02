<script setup lang="ts">
// Plugin element editor: bind a plugin (e.g. IRL Review or a code editor) and
// author its per-element config, stored on the lesson itself (IRL Review also
// stores its terms as a blob → plugin_config_cid). A plugin
// that is not on this device yet is held in the draft when picked and stored
// when the author saves the lesson.
import { computed, onMounted, ref, watch } from 'vue'
import { useI18n } from 'vue-i18n'
import { useLocalApi } from '@/composables/useLocalApi'
import { AppAlert, AppBadge, AppButton } from '@/components/ui'
import PluginHost from '@/components/plugin/PluginHost.vue'
import PluginCapabilityCard from './PluginCapabilityCard.vue'
import IrlReviewEditor from './IrlReviewEditor.vue'
import IrlReviewPreviewModal from './IrlReviewPreviewModal.vue'
import type {
  AvailablePlugin,
  Element,
  InstalledPlugin,
  IrlReviewConfig,
  PluginCapabilitySummary,
  PluginManifest,
  PreviewReceipt,
} from '@/types'
import { newestPerPlugin } from '@/utils/pluginVersion'
import {
  IRL_REVIEW_PLUGIN_ID,
  createDefaultIrlReviewConfig,
  parseIrlReviewConfig,
  serializeIrlReviewConfig,
  validateIrlReviewConfig,
} from '@/utils/irlReviewConfig'

const props = defineProps<{ element: Element }>()
const emit = defineEmits<{ updated: [Element]; dirty: [boolean]; 'preview-verified': [PreviewReceipt] }>()

const { invoke } = useLocalApi()
const { t, locale } = useI18n()

const plugins = ref<InstalledPlugin[]>([])
const available = ref<AvailablePlugin[]>([])
const installing = ref(false)
/** Manifest id of the picked plugin; a lesson names a plugin, not a version. */
const selectedId = ref(props.element.plugin_id ?? '')
const configJson = ref('')
let savedConfigJson = ''
const irlConfig = ref<IrlReviewConfig>(createDefaultIrlReviewConfig())
const capabilitySummary = ref<PluginCapabilitySummary | null>(null)
const previewReceipt = ref<PreviewReceipt | null>(null)
const checkingReceipt = ref(false)
const previewModalOpen = ref(false)
const configLoaded = ref(false)
const dirty = ref(false)
watch(dirty, value => emit('dirty', value), { flush: 'sync' })
const saving = ref(false)
const error = ref('')
/** Storing the lesson's plugin on this device failed (disk full, a write
 *  error). Kept apart from `error` so it can offer a retry. */
const installError = ref('')

const enabledPlugins = computed(() => newestPerPlugin(plugins.value.filter(p => p.enabled)))
const selectedPlugin = computed(() => enabledPlugins.value.find(p => p.plugin_id === selectedId.value) ?? null)
const pendingDownload = computed(() =>
  selectedPlugin.value ? null : available.value.find(p => p.plugin_id === selectedId.value) ?? null,
)
const keepsPlugin = computed(() => selectedId.value === props.element.plugin_id)
const isIrlReview = computed(() => selectedId.value === IRL_REVIEW_PLUGIN_ID)
const serializedIrlConfig = computed(() => serializeIrlReviewConfig(irlConfig.value))

/** The oldest version the lesson accepts: what it was saved with while the
 *  plugin is unchanged, otherwise the version it is being written against. */
const minVersion = computed(() =>
  (keepsPlugin.value ? props.element.plugin_min_version : null)
    ?? selectedPlugin.value?.version
    ?? pendingDownload.value?.version
    ?? null,
)

const visualEditor = computed(() => {
  const raw = selectedPlugin.value?.manifest_json
  if (!raw) return false
  try { return (JSON.parse(raw) as PluginManifest).authoring === true } catch { return false }
})
const authorJson = ref(props.element.content_inline ?? '')
function stageConfig(json: string) {
  authorJson.value = json
  dirty.value = true
}
function updateIrlConfig(next: IrlReviewConfig) {
  irlConfig.value = next
  configJson.value = serializeIrlReviewConfig(next)
  dirty.value = true
}
function size(bytes: number) {
  const large = bytes >= 1_000_000
  return new Intl.NumberFormat(locale.value, {
    style: 'unit',
    unit: large ? 'megabyte' : 'kilobyte',
    maximumFractionDigits: large ? 1 : 0,
  }).format(bytes / (large ? 1_000_000 : 1_000))
}
async function loadPlugins() {
  const [installed, waiting] = await Promise.all([
    invoke<InstalledPlugin[]>('plugin_list').catch(() => []),
    invoke<AvailablePlugin[]>('plugin_list_available').catch(() => []),
  ])
  plugins.value = installed
  available.value = waiting
}
function isCapabilitySummary(value: unknown): value is PluginCapabilitySummary {
  if (!value || typeof value !== 'object') return false
  const obj = value as Record<string, unknown>
  return (
    typeof obj.plugin_id === 'string'
    && typeof obj.expected_evidence === 'string'
    && typeof obj.evaluator_kind === 'string'
    && Array.isArray(obj.platforms)
    && typeof obj.mobile_compatibility_declared === 'boolean'
    && typeof obj.credential_eligible === 'boolean'
  )
}
async function loadCapabilitySummary(pluginId: string) {
  capabilitySummary.value = null
  if (!pluginId) return
  const summary = await invoke<unknown>('plugin_capability_summary', {
    pluginId,
  }).catch(() => null)
  if (selectedId.value === pluginId) {
    capabilitySummary.value = isCapabilitySummary(summary) ? summary : null
  }
}
let receiptRevision = 0
async function refreshPreviewReceipt() {
  const revision = ++receiptRevision
  previewReceipt.value = null
  if (!isIrlReview.value || !configLoaded.value) {
    checkingReceipt.value = false
    return
  }
  checkingReceipt.value = true
  const currentJson = serializedIrlConfig.value
  try {
    const receipt = await invoke<PreviewReceipt | null>('irl_get_preview_receipt', {
      elementId: props.element.id,
      configJson: currentJson,
    }).catch(() => null)
    if (revision === receiptRevision) {
      previewReceipt.value = receipt
    }
  } finally {
    if (revision === receiptRevision) checkingReceipt.value = false
  }
}
function onPreviewVerified(receipt: PreviewReceipt) {
  receiptRevision++
  checkingReceipt.value = false
  previewReceipt.value = receipt
  emit('preview-verified', receipt)
}
function changePlugin() {
  // A waiting plugin is only held in the draft here; save() stores it.
  error.value = ''
  installError.value = ''
  configJson.value = keepsPlugin.value ? savedConfigJson : ''
  authorJson.value = keepsPlugin.value ? props.element.content_inline ?? '' : ''
  if (selectedId.value === IRL_REVIEW_PLUGIN_ID) {
    irlConfig.value = parseIrlReviewConfig(configJson.value)
    configJson.value = serializeIrlReviewConfig(irlConfig.value)
  }
  dirty.value = true
}

watch(selectedId, (id) => {
  void loadCapabilitySummary(id)
})

watch([isIrlReview, serializedIrlConfig, configLoaded], () => {
  void refreshPreviewReceipt()
})

const configValid = computed(() => {
  if (isIrlReview.value) {
    return validateIrlReviewConfig(irlConfig.value).length === 0
  }
  if (!configJson.value.trim()) return true
  try {
    JSON.parse(configJson.value)
    return true
  } catch {
    return false
  }
})

/** Opening a lesson that already uses a plugin counts as using it. */
async function installLessonPlugin() {
  if (!props.element.plugin_id || !props.element.plugin_min_version) return
  installing.value = true
  installError.value = ''
  try {
    await invoke('plugin_ensure_installed', {
      pluginId: props.element.plugin_id,
      minVersion: props.element.plugin_min_version,
    })
  } catch (e) {
    installError.value = t('instructor.editors.plugin.installFailed', { error: String(e) })
  } finally {
    installing.value = false
  }
}
async function retryInstall() {
  // A failed install-on-save is retried by saving again.
  if (pendingDownload.value) return save()
  await installLessonPlugin()
  if (!installError.value) await loadPlugins()
}

onMounted(async () => {
  await installLessonPlugin()
  await loadPlugins()
  if (selectedId.value) {
    await loadCapabilitySummary(selectedId.value)
  }
  // Load existing config blob for display, best-effort.
  configJson.value = props.element.content_inline ?? ''
  if (props.element.plugin_config_cid) {
    try {
      configJson.value = await invoke<string>('content_get_text', {
        hash: props.element.plugin_config_cid,
      })
    } catch { /* config stays blank; saving writes a fresh blob */ }
  }
  if (selectedId.value === IRL_REVIEW_PLUGIN_ID) {
    irlConfig.value = parseIrlReviewConfig(configJson.value)
    configJson.value = serializeIrlReviewConfig(irlConfig.value)
  }
  savedConfigJson = configJson.value
  configLoaded.value = true
})

async function save() {
  if (!selectedId.value) {
    error.value = t('instructor.editors.plugin.errPickFirst')
    return
  }
  if (!visualEditor.value && !configValid.value) {
    error.value = t('instructor.editors.plugin.errFixConfig')
    return
  }
  saving.value = true
  error.value = ''
  try {
    if (pendingDownload.value) {
      installing.value = true
      installError.value = ''
      try {
        await invoke('plugin_ensure_installed', {
          pluginId: pendingDownload.value.plugin_id,
          minVersion: pendingDownload.value.version,
        })
        await loadPlugins()
      } catch (e) {
        installError.value = t('instructor.editors.plugin.installFailed', { error: String(e) })
        return
      } finally {
        installing.value = false
      }
    }
    const rawConfig = isIrlReview.value ? serializedIrlConfig.value : configJson.value
    let configCid: string | null = keepsPlugin.value ? props.element.plugin_config_cid ?? null : null
    if (isIrlReview.value) {
      const bytes = Array.from(new TextEncoder().encode(rawConfig))
      const result = await invoke<{ hash: string }>('content_add', { data: bytes })
      configCid = result.hash
    }
    const updated = await invoke<Element>('update_element', {
      elementId: props.element.id,
      req: {
        plugin_id: selectedId.value,
        plugin_min_version: minVersion.value,
        content_inline: (visualEditor.value ? authorJson.value : rawConfig) || '{}',
        ...(isIrlReview.value && { plugin_config_cid: configCid }),
      },
    })
    savedConfigJson = rawConfig
    emit('updated', updated)
    dirty.value = false
  } catch (e) {
    error.value = String(e)
  } finally {
    saving.value = false
  }
}
</script>

<template>
  <div class="space-y-4">
    <div class="flex items-center justify-between">
      <h3 class="text-sm font-semibold text-foreground">{{ $t('instructor.editors.plugin.heading') }}</h3>
      <AppButton v-if="dirty" size="xs" data-testid="plugin-editor-save" :loading="saving" @click="save">
        {{ $t('common.actions.save') }}
      </AppButton>
    </div>

    <div>
      <label class="mb-1 block text-xs font-medium text-muted-foreground">{{ $t('instructor.editors.plugin.installedLabel') }}</label>
      <select
        v-model="selectedId"
        :disabled="saving || installing || !configLoaded"
        class="w-full rounded-md border border-border bg-background px-3 py-2 text-sm"
        @change="changePlugin"
      >
        <option value="">{{ $t('instructor.editors.plugin.pickOption') }}</option>
        <option v-for="p in enabledPlugins" :key="p.plugin_id" :value="p.plugin_id">
          {{ p.name }} v{{ p.version }}
        </option>
        <option v-for="p in available" :key="p.plugin_id" :value="p.plugin_id">
          {{ p.name }} v{{ p.version }} · +{{ size(p.size_bytes) }}
        </option>
      </select>
      <p v-if="!enabledPlugins.length && !available.length" class="mt-1 text-xs text-warning-text">
        {{ $t('instructor.editors.plugin.noneInstalled') }}
      </p>
    </div>

    <div v-if="selectedPlugin" class="flex items-center gap-2 text-xs text-muted-foreground">
      <AppBadge size="xs">{{ selectedPlugin.source }}</AppBadge>
      <code class="truncate">{{ selectedPlugin.plugin_cid.slice(0, 24) }}…</code>
    </div>

    <PluginCapabilityCard :summary="capabilitySummary" />

    <AppAlert v-if="installError" variant="error" role="alert">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <span>{{ installError }}</span>
        <AppButton size="xs" variant="outline" data-testid="plugin-install-retry" @click="retryInstall">
          {{ $t('common.actions.retry') }}
        </AppButton>
      </div>
    </AppAlert>

    <p v-if="installing" class="text-sm text-muted-foreground" role="status">{{ $t('plugins.host.loading') }}</p>
    <p
      v-else-if="pendingDownload"
      class="rounded-md border border-dashed border-border px-3 py-6 text-center text-sm text-muted-foreground"
      role="status"
    >
      {{ $t('instructor.editors.plugin.downloadsOnSave', { name: pendingDownload.name, size: size(pendingDownload.size_bytes) }) }}
    </p>
    <PluginHost
      v-else-if="visualEditor && configLoaded"
      :key="selectedId"
      class="min-h-128"
      :element="{ ...element, plugin_id: selectedId, plugin_min_version: minVersion, content_inline: authorJson || null, content_cid: keepsPlugin ? element.content_cid : null }"
      mode="author"
      @author-config="stageConfig"
    />
    <IrlReviewEditor
      v-else-if="isIrlReview && configLoaded"
      :model-value="irlConfig"
      :receipt="previewReceipt"
      :checking-receipt="checkingReceipt"
      @update:model-value="updateIrlConfig"
      @open-preview="previewModalOpen = true"
    />
    <div v-else>
      <label class="mb-1 block text-xs font-medium text-muted-foreground">
        {{ $t('instructor.editors.plugin.configLabel') }}
      </label>
      <textarea
        v-model="configJson"
        rows="14"
        class="w-full rounded-md border bg-background p-3 font-mono text-xs"
        :class="configValid ? 'border-border' : 'border-error'"
        :placeholder="configLoaded ? '{ }' : $t('common.actions.loading')"
        @input="dirty = true"
      />
      <p v-if="!configValid" class="text-xs text-error">{{ $t('instructor.editors.plugin.invalidJson') }}</p>
    </div>

    <IrlReviewPreviewModal
      v-if="isIrlReview && previewModalOpen"
      :key="serializedIrlConfig"
      :element="{ ...element, plugin_id: selectedId, plugin_min_version: minVersion, content_inline: serializedIrlConfig }"
      :config="irlConfig"
      :config-json="serializedIrlConfig"
      @close="previewModalOpen = false"
      @verified="onPreviewVerified"
    />

    <p v-if="error" class="text-sm text-error">{{ error }}</p>
  </div>
</template>

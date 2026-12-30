import { createApp } from 'vue'
import { isTauri } from '@tauri-apps/api/core'
import { getCurrentWebviewWindow } from '@tauri-apps/api/webviewWindow'
import App from './App.vue'
import router from './router'
import { i18n } from './i18n'
import { initMotion } from './composables/useMotion'
import { initLocale } from './composables/useLocale'
import { showOnFirstPaint } from './composables/launchWindow'
import { isMobilePlatform } from './composables/usePlatform'
import { installKeyboardViewport } from './utils/keyboardViewport'
import './assets/fonts.css'
import './assets/scriptFonts'
import './assets/css/main.css'

// Apply the last-known language + text direction before first render, awaiting
// the cached locale's messages so setup-time t() calls resolve correctly.
initMotion()
await initLocale()

const app = createApp(App)
app.use(router)
app.use(i18n)
app.mount('#app')

// Keep the app above the keyboard when it shrinks the visual viewport.
if (isMobilePlatform) installKeyboardViewport()

// The window was created hidden; show it with the themed first frame.
if (isTauri()) showOnFirstPaint(() => { void getCurrentWebviewWindow().show().catch(() => {}) })

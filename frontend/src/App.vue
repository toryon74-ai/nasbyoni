<template>
  <div class="wallpaper" :class="wallClass" :style="wallStyle"><div class="grain"></div></div>
  <div class="root">
    <PublicShare v-if="isPublic" />
    <div v-else-if="!store.ready" class="boot">
      <img src="/favicon.svg" width="64" height="64" alt="" />
      <div class="spinner"></div>
    </div>
    <Setup v-else-if="store.needsSetup" />
    <Login v-else-if="!store.user" />
    <Desktop v-else />
  </div>
  <div class="toasts">
    <TransitionGroup name="fade">
      <div v-for="t in store.toasts" :key="t.id" class="toast glass" :class="t.type">
        <component :is="toastIcon(t.type)" :size="18" />
        <span>{{ t.message }}</span>
      </div>
    </TransitionGroup>
  </div>
</template>

<script setup>
import { computed, onMounted, watch } from 'vue'
import { CheckCircle2, AlertTriangle, Info } from 'lucide-vue-next'
import { store, loadSession } from './store'
import { getToken } from './api'
const wallUrl = (w) => (String(w).startsWith('/api/auth/wallpaper') ? `${w}&token=${encodeURIComponent(getToken() || '')}` : String(w).replace(/["\\]/g, ''))
import { setLang } from './i18n'
import Setup from './views/Setup.vue'
import Login from './views/Login.vue'
import Desktop from './views/Desktop.vue'
import PublicShare from './views/PublicShare.vue'

const isPublic = location.pathname.startsWith('/s/')

const presets = ['aurora', 'sunset', 'ocean', 'forest', 'graphite', 'dawn']
const wallClass = computed(() => (presets.includes(store.settings.wallpaper) ? 'wp-' + store.settings.wallpaper : ''))
const wallStyle = computed(() =>
  presets.includes(store.settings.wallpaper) ? {} : { backgroundImage: `url("${wallUrl(store.settings.wallpaper)}")` },
)
const toastIcon = (t) => (t === 'success' ? CheckCircle2 : t === 'error' ? AlertTriangle : Info)

watch(
  () => [store.settings.theme, store.settings.accent],
  ([theme, accent]) => {
    const light = theme === 'light' || (theme === 'auto' && window.matchMedia('(prefers-color-scheme: light)').matches)
    document.documentElement.classList.toggle('light', light)
    if (accent) document.documentElement.style.setProperty('--accent', accent)
  },
  { immediate: true },
)
watch(() => store.user?.lang, (l) => l && setLang(l))

onMounted(async () => {
  window.addEventListener('nb-unauthorized', () => { if (store.user) store.user = null })
  if (isPublic) return
  try {
    await loadSession()
  } catch {
    setTimeout(() => location.reload(), 3000)
  }
})
</script>

<style>
.root { position: relative; z-index: 1; height: 100%; }
.boot { height: 100%; display: grid; place-items: center; align-content: center; gap: 22px; }
.toasts { position: fixed; right: 16px; bottom: 16px; z-index: 100000; display: flex; flex-direction: column; gap: 8px; max-width: min(420px, calc(100vw - 32px)); }
.toast { display: flex; gap: 10px; align-items: flex-start; padding: 12px 14px; border-radius: 14px; font-size: 13.5px; line-height: 1.45; background: var(--glass-strong); }
.toast.success svg { color: var(--ok); flex: none; }
.toast.error svg { color: var(--danger); flex: none; }
.toast.info svg { color: var(--info); flex: none; }
</style>

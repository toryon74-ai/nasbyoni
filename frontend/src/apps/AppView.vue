<template>
  <div class="av">
    <div class="bar">
      <button class="btn sm icon" :title="t('Recharger')" @click="reload"><RotateCw :size="14" /></button>
      <button class="btn sm icon" :title="t('Accueil de l’application')" @click="home"><House :size="14" /></button>
      <div class="addr"><Lock :size="13" /><span class="mono ellipsis">{{ shown }}</span></div>
      <span class="badge ok tiny-b" :title="t('Accessible uniquement aux personnes connectées au NAS')"><ShieldCheck :size="12" />{{ t('protégé') }}</span>
      <button class="btn sm icon" :title="t('Ouvrir dans un nouvel onglet')" @click="openTab"><ExternalLink :size="14" /></button>
    </div>
    <div class="frame-wrap">
      <iframe ref="frame" :key="k" :src="src" allow="fullscreen; clipboard-read; clipboard-write; autoplay; camera; microphone" referrerpolicy="same-origin" @load="loading = false"></iframe>
      <div v-if="loading" class="loading"><div class="spinner"></div><span class="small muted">{{ t('Ouverture de {n}…', { n: title || id }) }}</span></div>
    </div>
  </div>
</template>

<script setup>
import { computed, ref } from 'vue'
import { RotateCw, House, Lock, ShieldCheck, ExternalLink } from 'lucide-vue-next'
import { appUrl } from '../api'
import { t } from '../i18n'

const props = defineProps({ id: String, title: String, path: { type: String, default: '/' } })
const k = ref(0)
const loading = ref(true)
const frame = ref(null)
const src = ref(appUrl(props.id, props.path))
const shown = computed(() => src.value.replace(/^https?:\/\//, ''))
function reload() {
  loading.value = true
  try { frame.value.contentWindow.location.reload() } catch { k.value++ }
}
function home() { loading.value = true; src.value = appUrl(props.id, props.path) + (src.value.includes('#') ? '' : '#'); k.value++ }
function openTab() {
  let u = src.value
  try { u = frame.value.contentWindow.location.href } catch { /* autre origine */ }
  window.open(u, '_blank', 'noopener')
}
</script>

<style scoped>
.av { display: flex; flex-direction: column; height: 100%; }
.bar { display: flex; align-items: center; gap: 6px; padding: 7px 10px; border-bottom: 1px solid var(--border); }
.addr { flex: 1; min-width: 0; display: flex; align-items: center; gap: 7px; height: 30px; padding: 0 12px; border-radius: 9px; background: var(--panel); border: 1px solid var(--border); color: var(--muted); }
.tiny-b { height: 22px; }
.frame-wrap { flex: 1; position: relative; background: #fff; }
iframe { width: 100%; height: 100%; border: 0; display: block; background: #fff; }
.loading { position: absolute; inset: 0; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 12px; background: var(--glass-strong); }
</style>

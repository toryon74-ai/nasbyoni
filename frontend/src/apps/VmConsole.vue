<template>
  <div class="console">
    <div class="bar">
      <span class="badge" :class="status === 'connected' ? 'ok' : status === 'error' ? 'danger' : 'warn'">{{ statusLabel }}</span>
      <div class="grow"></div>
      <button class="btn sm" :title="t('Envoyer Ctrl+Alt+Suppr')" @click="rfb && rfb.sendCtrlAltDel()"><Keyboard :size="14" />Ctrl+Alt+Suppr</button>
      <button class="btn sm" :title="t('Coller du texte dans la VM')" @click="pasteText"><ClipboardPaste :size="14" />{{ t('Coller') }}</button>
      <button class="btn sm" :class="{ primary: scale }" @click="toggleScale"><Scaling :size="14" />{{ t('Ajuster') }}</button>
      <button class="btn sm" @click="fullscreen"><Expand :size="14" /></button>
      <button class="btn sm" @click="power('reboot')" :title="t('Redémarrer')"><RotateCcw :size="14" /></button>
      <button class="btn sm" @click="power('shutdown')" :title="t('Arrêter')"><Power :size="14" /></button>
      <button class="btn sm" @click="connect"><RefreshCw :size="14" />{{ t('Reconnecter') }}</button>
    </div>
    <div ref="screen" class="screen"></div>
  </div>
</template>

<script setup>
import { computed, onMounted, onUnmounted, ref } from 'vue'
import RFB from '@novnc/novnc'
import { Keyboard, ClipboardPaste, Scaling, Expand, RotateCcw, Power, RefreshCw } from 'lucide-vue-next'
import { api, wsUrl } from '../api'
import { toastError } from '../store'
import { t } from '../i18n'

const props = defineProps({ name: String })
const screen = ref(null)
const status = ref('connecting')
const scale = ref(true)
let rfb = null

const statusLabel = computed(() => ({ connecting: t('connexion…'), connected: t('connecté'), disconnected: t('déconnecté'), error: t('erreur') })[status.value])

function connect() {
  if (rfb) { try { rfb.disconnect() } catch { /* */ } }
  status.value = 'connecting'
  rfb = new RFB(screen.value, wsUrl(`/vms/${props.name}/vnc`), { wsProtocols: ['binary'] })
  rfb.scaleViewport = scale.value
  rfb.resizeSession = false
  rfb.focusOnClick = true
  rfb.addEventListener('connect', () => (status.value = 'connected'))
  rfb.addEventListener('disconnect', (e) => (status.value = e.detail.clean ? 'disconnected' : 'error'))
}
function toggleScale() { scale.value = !scale.value; if (rfb) rfb.scaleViewport = scale.value }
function fullscreen() { screen.value?.requestFullscreen?.() }
async function pasteText() {
  const txt = prompt(t('Texte à taper dans la VM :'))
  if (!txt || !rfb) return
  // frappe caractère par caractère (fonctionne même sans presse-papiers partagé)
  for (const ch of txt) {
    const code = ch.codePointAt(0)
    const keysym = code < 0x100 ? code : 0x01000000 + code
    rfb.sendKey(keysym, null, true)
    rfb.sendKey(keysym, null, false)
    await new Promise((r) => setTimeout(r, 8))
  }
}
async function power(action) {
  try { await api.post(`/vms/${props.name}/action`, { action }) } catch (e) { toastError(e) }
}
onMounted(connect)
onUnmounted(() => { try { rfb && rfb.disconnect() } catch { /* */ } })
</script>

<style scoped>
.console { display: flex; flex-direction: column; height: 100%; background: #000; }
.bar { display: flex; gap: 6px; align-items: center; padding: 8px; background: var(--glass-strong); border-bottom: 1px solid var(--border); flex-wrap: wrap; }
.grow { flex: 1; }
.screen { flex: 1; min-height: 0; overflow: hidden; background: #000; }
</style>

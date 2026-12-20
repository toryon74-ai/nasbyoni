<template>
  <div class="term">
    <div class="bar"><span class="badge" :class="connected ? 'ok' : 'danger'">{{ connected ? t('connecté (root)') : t('déconnecté') }}</span><div class="grow"></div><button class="btn sm" @click="connect"><RefreshCw :size="14" />{{ t('Reconnecter') }}</button></div>
    <div ref="el" class="screen"></div>
  </div>
</template>

<script setup>
import { onMounted, onUnmounted, ref } from 'vue'
import { Terminal } from '@xterm/xterm'
import { FitAddon } from '@xterm/addon-fit'
import '@xterm/xterm/css/xterm.css'
import { RefreshCw } from 'lucide-vue-next'
import { wsUrl } from '../api'
import { t } from '../i18n'

const el = ref(null)
const connected = ref(false)
let term, fit, ws, ro

function send(o) { if (ws && ws.readyState === 1) ws.send(JSON.stringify(o)) }
function connect() {
  if (ws) ws.close()
  ws = new WebSocket(wsUrl('/terminal'))
  ws.binaryType = 'arraybuffer'
  ws.onopen = () => { connected.value = true; fit.fit(); send({ t: 'r', c: term.cols, r: term.rows }); term.focus() }
  ws.onclose = () => (connected.value = false)
  ws.onmessage = (e) => term.write(typeof e.data === 'string' ? e.data : new Uint8Array(e.data))
}
onMounted(() => {
  term = new Terminal({ fontFamily: 'JetBrains Mono, Menlo, Consolas, monospace', fontSize: 13, cursorBlink: true, theme: { background: '#0b0f1c', foreground: '#dfe6ff', cursor: '#7c5cff', selectionBackground: '#7c5cff66' } })
  fit = new FitAddon()
  term.loadAddon(fit)
  term.open(el.value)
  term.onData((d) => send({ t: 'i', d }))
  term.onResize(({ cols, rows }) => send({ t: 'r', c: cols, r: rows }))
  ro = new ResizeObserver(() => { try { fit.fit() } catch { /* */ } })
  ro.observe(el.value)
  connect()
})
onUnmounted(() => { ro && ro.disconnect(); ws && ws.close(); term && term.dispose() })
</script>

<style scoped>
.term { display: flex; flex-direction: column; height: 100%; background: #0b0f1c; }
.bar { display: flex; align-items: center; gap: 8px; padding: 6px 10px; border-bottom: 1px solid var(--border); background: var(--glass-strong); }
.grow { flex: 1; }
.screen { flex: 1; min-height: 0; padding: 6px 8px; }
</style>

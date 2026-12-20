<template>
  <div class="card col st">
    <div class="row between wrap">
      <div class="row"><Gauge :size="20" /><h3>{{ t('Test de débit') }}</h3></div>
      <div class="row" style="gap: 6px">
        <button class="btn sm" :class="{ primary: mode === 'internet' }" :disabled="busy" @click="mode = 'internet'"><Globe :size="14" />{{ t('Internet (NAS ↔ Internet)') }}</button>
        <button class="btn sm" :class="{ primary: mode === 'lan' }" :disabled="busy" @click="mode = 'lan'"><Wifi :size="14" />{{ t('Réseau local (cet appareil ↔ NAS)') }}</button>
      </div>
    </div>
    <div class="tiny muted">{{ mode === 'internet' ? t('Le NAS mesure son débit vers Internet avec les serveurs de Cloudflare (le plus proche est choisi tout seul), 4 connexions en parallèle.') : t('Mesure le débit entre cet appareil (PC, téléphone) et le NAS, comme OpenSpeedTest : utile pour vérifier votre Wi-Fi ou votre câble.') }}</div>

    <div class="dials">
      <div class="dial">
        <span class="k">{{ t('Latence') }}</span>
        <span class="v">{{ cur.ping_ms != null ? cur.ping_ms.toFixed(1) : '—' }}<small> ms</small></span>
        <span class="tiny faint">{{ t('gigue') }} {{ cur.jitter_ms != null ? cur.jitter_ms.toFixed(1) + ' ms' : '—' }}</span>
      </div>
      <div class="dial" :class="{ on: cur.phase === 'download' }">
        <span class="k"><ArrowDown :size="14" /> {{ t('Réception') }}</span>
        <span class="v">{{ fmt(cur.phase === 'download' ? cur.live_bps : cur.down_bps) }}<small> Mbit/s</small></span>
        <span class="tiny faint">{{ mo(cur.phase === 'download' ? cur.live_bps : cur.down_bps) }}</span>
      </div>
      <div class="dial" :class="{ on: cur.phase === 'upload' }">
        <span class="k"><ArrowUp :size="14" /> {{ t('Envoi') }}</span>
        <span class="v">{{ fmt(cur.phase === 'upload' ? cur.live_bps : cur.up_bps) }}<small> Mbit/s</small></span>
        <span class="tiny faint">{{ mo(cur.phase === 'upload' ? cur.live_bps : cur.up_bps) }}</span>
      </div>
    </div>
    <div v-if="busy" class="progress"><div :style="{ width: Math.round((cur.progress || 0) * 100) + '%' }"></div></div>
    <div class="row between wrap">
      <span class="tiny muted">
        <template v-if="busy">{{ phaseLabel }}</template>
        <template v-else-if="cur.server">{{ cur.server }}<template v-if="cur.isp"> · {{ cur.isp }}</template></template>
      </span>
      <button class="btn primary" :disabled="busy" @click="run"><span v-if="busy" class="spinner"></span><Play v-else :size="15" />{{ busy ? t('Test en cours…') : t('Lancer le test') }}</button>
    </div>
    <div v-if="cur.error" class="notice danger small"><AlertTriangle :size="16" />{{ cur.error }}</div>

    <template v-if="history.length && mode === 'internet'">
      <h4>{{ t('Historique') }}</h4>
      <div class="table-wrap"><table class="table small">
        <thead><tr><th>{{ t('Date') }}</th><th>{{ t('Latence') }}</th><th>{{ t('Réception') }}</th><th>{{ t('Envoi') }}</th><th>{{ t('Serveur') }}</th></tr></thead>
        <tbody><tr v-for="(h, i) in history.slice(0, 10)" :key="i">
          <td class="tiny">{{ date(h.at) }}</td><td>{{ h.ping_ms.toFixed(0) }} ms</td>
          <td><b>{{ fmt(h.down_bps) }}</b> Mbit/s <span class="tiny faint">({{ mo(h.down_bps) }})</span></td>
          <td><b>{{ fmt(h.up_bps) }}</b> Mbit/s <span class="tiny faint">({{ mo(h.up_bps) }})</span></td>
          <td class="tiny muted">{{ h.server }}</td></tr></tbody></table></div>
    </template>
  </div>
</template>

<script setup>
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { Gauge, Globe, Wifi, ArrowDown, ArrowUp, Play, AlertTriangle } from 'lucide-vue-next'
import { api, date, getToken } from '../api'
import { store } from '../store'
import { t } from '../i18n'

const mode = ref(store.user?.role === 'admin' ? 'internet' : 'lan')
const cur = ref({ phase: 'idle' })
const history = ref([])
const busy = ref(false)
let poll
const fmt = (bps) => (bps ? (bps / 1e6 >= 100 ? Math.round(bps / 1e6) : (bps / 1e6).toFixed(1)) : '—')
const mo = (bps) => (bps ? (bps / 8 / 1e6).toFixed(1) + ' Mo/s' : '')
const phaseLabel = computed(() => ({ ping: t('Mesure de la latence…'), download: t('Mesure du débit de réception…'), upload: t('Mesure du débit d’envoi…') })[cur.value.phase] || '')

async function loadInternet() {
  try {
    const r = await api.get('/speedtest/internet')
    history.value = r.history
    if (mode.value === 'internet') cur.value = r.current
    busy.value = !!r.current.running
    if (busy.value && !poll) poll = setInterval(loadInternet, 400)
    if (!busy.value && poll) { clearInterval(poll); poll = null }
  } catch { /* non administrateur */ }
}

async function run() {
  cur.value = { phase: 'ping' }
  if (mode.value === 'internet') {
    try { await api.post('/speedtest/internet'); busy.value = true; poll = setInterval(loadInternet, 400) } catch (e) { cur.value = { phase: 'error', error: e.message } }
  } else {
    busy.value = true
    try { await lanTest() } catch (e) { cur.value.error = e.message } finally { busy.value = false; cur.value.phase = 'done'; cur.value.live_bps = 0 }
  }
}

// ---------------------------------------------------------------- test local dans le navigateur
const SECS = 8
const auth = () => ({ Authorization: 'Bearer ' + getToken() })

async function lanTest() {
  // latence
  const pings = []
  for (let i = 0; i < 12; i++) {
    const t0 = performance.now()
    await fetch('/api/speedtest/lan/ping', { headers: auth(), cache: 'no-store' })
    pings.push(performance.now() - t0)
  }
  pings.shift()
  const jit = pings.slice(1).reduce((a, p, i) => a + Math.abs(p - pings[i]), 0) / (pings.length - 1)
  pings.sort((a, b) => a - b)
  cur.value = { ...cur.value, ping_ms: pings[Math.floor(pings.length / 2)], jitter_ms: jit, server: t('Ce NAS') }

  cur.value.phase = 'download'
  cur.value.down_bps = await phase(async (count, signal) => {
    const r = await fetch('/api/speedtest/lan/download?mb=2048', { headers: auth(), cache: 'no-store', signal })
    const reader = r.body.getReader()
    for (;;) { const { done, value } = await reader.read(); if (done) break; count(value.length) }
  })

  cur.value.phase = 'upload'
  const blob = new Blob([crypto.getRandomValues(new Uint8Array(65536))].concat(Array(127).fill(null).map(() => crypto.getRandomValues(new Uint8Array(65536)))))
  cur.value.up_bps = await phase((count, signal) => new Promise((resolve) => {
    const loop = () => {
      if (signal.aborted) return resolve()
      const x = new XMLHttpRequest()
      let last = 0
      x.upload.onprogress = (e) => { count(e.loaded - last); last = e.loaded }
      x.onloadend = loop
      signal.addEventListener('abort', () => x.abort(), { once: true })
      x.open('POST', '/api/speedtest/lan/upload')
      x.setRequestHeader('Authorization', 'Bearer ' + getToken())
      x.send(blob)
    }
    loop()
  }))
}

/** 4 flux en parallèle pendant SECS secondes ; renvoie le débit moyen (bit/s) hors 1re seconde. */
async function phase(worker) {
  const ctl = new AbortController()
  let total = 0
  const start = performance.now()
  const samples = [[start, 0]]
  const count = (n) => { total += n }
  const jobs = Array.from({ length: 4 }, () => worker(count, ctl.signal).catch(() => {}))
  await new Promise((res) => {
    const iv = setInterval(() => {
      const now = performance.now()
      samples.push([now, total])
      const old = samples.find((s) => now - s[0] <= 2000) || samples[0]
      cur.value.live_bps = ((total - old[1]) * 8) / Math.max(0.25, (now - old[0]) / 1000)
      cur.value.progress = Math.min(1, (now - start) / (SECS * 1000))
      if (now - start >= SECS * 1000) { clearInterval(iv); res() }
    }, 250)
  })
  ctl.abort()
  await Promise.race([Promise.all(jobs), new Promise((r) => setTimeout(r, 1500))])
  const s1 = samples.find((s) => s[0] - start >= 1000) || samples[0]
  return ((total - s1[1]) * 8) / Math.max(1, (performance.now() - s1[0]) / 1000)
}

onMounted(loadInternet)
onUnmounted(() => poll && clearInterval(poll))
</script>

<style scoped>
.dials { display: grid; grid-template-columns: repeat(3, 1fr); gap: 10px; }
.dial { display: flex; flex-direction: column; align-items: center; gap: 4px; padding: 16px 10px; border-radius: 14px; background: var(--panel); border: 1px solid var(--border); transition: border-color 0.2s, box-shadow 0.2s; }
.dial.on { border-color: var(--accent); box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent) 22%, transparent); }
.dial .k { display: flex; align-items: center; gap: 4px; font-size: 12px; color: var(--muted); }
.dial .v { font-size: 34px; font-weight: 800; letter-spacing: -0.5px; font-variant-numeric: tabular-nums; }
.dial .v small { font-size: 13px; font-weight: 500; color: var(--muted); }
@media (max-width: 640px) { .dials { grid-template-columns: 1fr; } }
</style>

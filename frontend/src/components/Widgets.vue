<template>
  <div class="col widgets-col">
    <div v-if="store.desk.widgets.clock" class="w glass clock">
      <div class="time">{{ time }}</div>
      <div class="muted date">{{ dateStr }}</div>
    </div>

    <div v-if="store.desk.widgets.system" class="w glass">
      <div class="row between head"><h4>{{ t('Système') }}</h4><span class="tiny faint">{{ uptime }}</span></div>
      <div class="rings">
        <Ring :value="s.cpu_percent || 0" :label="'CPU'" color="#7c5cff" />
        <Ring :value="memPct" :label="t('RAM')" color="#00c2ff" :sub="bytes(s.mem_used, 1)" />
        <Ring :value="tempPct" :label="t('Temp.')" color="#ff7a59" :text="temp ? Math.round(temp) + '°' : '—'" />
      </div>
      <Spark :points="(s.history || []).map((h) => h.cpu)" color="#7c5cff" :max="100" />
    </div>

    <div v-if="store.desk.widgets.storage" class="w glass">
      <div class="row between head"><h4>{{ t('Stockage') }}</h4></div>
      <div v-for="p in pools" :key="p.name" class="pool">
        <div class="row between small">
          <span class="row" style="gap: 6px"><HardDrive :size="14" />{{ p.kind === 'system' ? t('Système (DATA)') : p.name }}<span v-if="p.level" class="badge">RAID {{ p.level }}</span></span>
          <span class="muted tiny">{{ bytes(p.used) }} / {{ bytes(p.size) }}</span>
        </div>
        <div class="progress" :class="{ warn: pctOf(p) > 80, danger: pctOf(p) > 92 }"><div :style="{ width: pctOf(p) + '%' }"></div></div>
        <div v-if="p.raid && p.raid.sync_percent != null" class="tiny warn-text">{{ t('Synchronisation') }} {{ p.raid.sync_percent }} %</div>
        <div v-else-if="p.raid && p.raid.failed > 0" class="tiny danger-text">{{ t('RAID dégradé !') }}</div>
      </div>
    </div>

    <div v-if="store.desk.widgets.network" class="w glass">
      <div class="row between head"><h4>{{ t('Réseau') }}</h4><span class="tiny faint">{{ ips }}</span></div>
      <div class="row net">
        <div class="stat"><span class="k"><ArrowDown :size="12" /> {{ t('Réception') }}</span><span class="v small-v">{{ rate(s.net_rx_rate) }}</span></div>
        <div class="stat"><span class="k"><ArrowUp :size="12" /> {{ t('Envoi') }}</span><span class="v small-v">{{ rate(s.net_tx_rate) }}</span></div>
      </div>
      <Spark :points="(s.history || []).map((h) => h.rx)" color="#00c2ff" />
    </div>
  </div>
</template>

<script setup>
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { HardDrive, ArrowDown, ArrowUp } from 'lucide-vue-next'
import { api, bytes, rate, duration } from '../api'
import { store } from '../store'
import { lang } from '../i18n'
import Ring from './Ring.vue'
import Spark from './Spark.vue'

const s = ref({})
const pools = ref([])
const info = ref(null)
const time = ref('')
const dateStr = ref('')
const memPct = computed(() => (s.value.mem_total ? (s.value.mem_used / s.value.mem_total) * 100 : 0))
const temp = computed(() => {
  const ts = (s.value.temps || []).map((x) => x[1])
  return ts.length ? Math.max(...ts) : 0
})
const tempPct = computed(() => Math.min(100, temp.value))
const uptime = computed(() => (s.value.uptime ? duration(s.value.uptime) : ''))
const ips = computed(() => (info.value?.ips || []).slice(0, 1).join(', '))
const pctOf = (p) => (p.size ? Math.round((p.used / p.size) * 100) : 0)

function tick() {
  const d = new Date()
  time.value = d.toLocaleTimeString(lang.value, { hour: '2-digit', minute: '2-digit' })
  dateStr.value = d.toLocaleDateString(lang.value, { weekday: 'long', day: 'numeric', month: 'long' })
}
async function load() { try { s.value = await api.get('/system/stats') } catch { /* */ } }
async function loadPools() { try { pools.value = await api.get('/storage/pools') } catch { /* */ } }
let t1, t2, t3
onMounted(async () => {
  tick(); load(); loadPools()
  try { info.value = await api.get('/system/info') } catch { /* */ }
  t1 = setInterval(load, 3000); t2 = setInterval(loadPools, 20000); t3 = setInterval(tick, 10000)
})
onUnmounted(() => { clearInterval(t1); clearInterval(t2); clearInterval(t3) })
</script>

<style scoped>
.widgets-col { gap: 14px; }
.w { border-radius: 20px; padding: 16px; display: flex; flex-direction: column; gap: 12px; }
.head h4 { color: var(--muted); }
.clock .time { font-size: 44px; font-weight: 300; letter-spacing: -0.03em; line-height: 1; }
.clock .date { text-transform: capitalize; }
.rings { display: grid; grid-template-columns: repeat(3, 1fr); gap: 6px; }
.pool { display: flex; flex-direction: column; gap: 6px; }
.net { gap: 24px; }
.small-v { font-size: 16px; }
.stat .k { display: inline-flex; align-items: center; gap: 4px; }
</style>

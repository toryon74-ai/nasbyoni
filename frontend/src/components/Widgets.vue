<template>
  <div class="col widgets-col">
    <div v-if="store.desk.widgets.clock" class="w glass clock">
      <div class="row between" style="align-items: flex-start">
        <div>
          <div class="time">{{ time }}</div>
          <div class="muted date">{{ dateStr }}</div>
        </div>
        <button v-if="wx" class="wnow" :title="t('Changer de ville')" @click="cityDlg = true">
          <component :is="wIcon(wx.code, wx.day)" :size="30" />
          <span class="wt">{{ Math.round(wx.temp) }}°</span>
        </button>
        <button v-else class="btn xs ghost" @click="cityDlg = true"><CloudSun :size="14" />{{ t('Météo') }}</button>
      </div>
      <template v-if="wx">
        <div class="tiny muted">{{ store.desk.city?.name }} · {{ t(wLabel(wx.code)) }} · {{ t('vent {v} km/h', { v: Math.round(wx.wind) }) }}</div>
        <div class="days">
          <div v-for="(d, i) in wx.daily.slice(1)" :key="i" class="day">
            <span class="tiny faint">{{ dayName(d.date) }}</span>
            <component :is="wIcon(d.code, 1)" :size="16" />
            <span class="tiny">{{ Math.round(d.max) }}° <span class="faint">{{ Math.round(d.min) }}°</span></span>
          </div>
        </div>
      </template>
      <div v-if="cityDlg" class="citybox col">
        <input class="input" v-model="cityQ" :placeholder="t('Votre ville…')" autofocus @input="findCity" @keydown.esc="cityDlg = false" />
        <button v-for="c in cities" :key="c.lat + ',' + c.lon" class="cityopt" @click="pickCity(c)">{{ c.name }} <span class="faint tiny">{{ [c.region, c.country].filter(Boolean).join(', ') }}</span></button>
        <div class="row between">
          <button v-if="store.desk.city" class="btn xs ghost" @click="pickCity(null)">{{ t('Masquer la météo') }}</button>
          <button class="btn xs" @click="cityDlg = false">{{ t('Fermer') }}</button>
        </div>
      </div>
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
import { HardDrive, ArrowDown, ArrowUp, Sun, Moon, CloudSun, CloudMoon, Cloud, CloudFog, CloudDrizzle, CloudRain, CloudSnow, CloudLightning } from 'lucide-vue-next'
import { api, bytes, rate, duration } from '../api'
import { store, saveDesk } from '../store'
import { lang, t } from '../i18n'
import Ring from './Ring.vue'
import Spark from './Spark.vue'

// ---------- météo (codes WMO d'Open-Meteo)
const wx = ref(null)
const cityDlg = ref(false)
const cityQ = ref('')
const cities = ref([])
function wIcon(c, day) {
  if (c === 0 || c === 1) return day ? Sun : Moon
  if (c === 2) return day ? CloudSun : CloudMoon
  if (c === 3) return Cloud
  if (c === 45 || c === 48) return CloudFog
  if (c >= 51 && c <= 57) return CloudDrizzle
  if ((c >= 61 && c <= 67) || (c >= 80 && c <= 82)) return CloudRain
  if ((c >= 71 && c <= 77) || c === 85 || c === 86) return CloudSnow
  if (c >= 95) return CloudLightning
  return Cloud
}
function wLabel(c) {
  if (c === 0) return 'Ciel dégagé'
  if (c === 1 || c === 2) return 'Peu nuageux'
  if (c === 3) return 'Couvert'
  if (c === 45 || c === 48) return 'Brouillard'
  if (c >= 51 && c <= 57) return 'Bruine'
  if ((c >= 61 && c <= 67) || (c >= 80 && c <= 82)) return 'Pluie'
  if ((c >= 71 && c <= 77) || c === 85 || c === 86) return 'Neige'
  if (c >= 95) return 'Orage'
  return 'Nuageux'
}
const dayName = (d) => new Date(d + 'T12:00').toLocaleDateString(lang.value === 'en' ? 'en-GB' : 'fr-FR', { weekday: 'short' })
async function loadWeather() {
  const c = store.desk.city
  if (!c) { wx.value = null; return }
  try { wx.value = await api.get(`/weather?lat=${c.lat}&lon=${c.lon}`) } catch { wx.value = null }
}
let cityTimer
function findCity() {
  clearTimeout(cityTimer)
  cityTimer = setTimeout(async () => { try { cities.value = await api.get('/weather/search?q=' + encodeURIComponent(cityQ.value)) } catch { cities.value = [] } }, 300)
}
function pickCity(c) {
  saveDesk({ city: c ? { name: c.name, lat: c.lat, lon: c.lon } : null })
  cityDlg.value = false
  cities.value = []
  cityQ.value = ''
  setTimeout(loadWeather, 50)
}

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
  loadWeather(); t4 = setInterval(loadWeather, 30 * 60000)
})
let t4
onUnmounted(() => { clearInterval(t1); clearInterval(t2); clearInterval(t3); clearInterval(t4) })
</script>

<style scoped>
.widgets-col { gap: 14px; }
.w { border-radius: 20px; padding: 16px; display: flex; flex-direction: column; gap: 12px; }
.head h4 { color: var(--muted); }
.clock .time { font-size: 44px; font-weight: 300; letter-spacing: -0.03em; line-height: 1; }
.clock .date { text-transform: capitalize; }
.clock { position: relative; }
.wnow { display: flex; align-items: center; gap: 6px; background: none; border: none; color: var(--text); cursor: pointer; padding: 2px; border-radius: 10px; }
.wnow:hover { background: var(--panel); }
.wt { font-size: 26px; font-weight: 300; }
.days { display: grid; grid-template-columns: repeat(3, 1fr); gap: 6px; margin-top: 4px; }
.day { display: flex; flex-direction: column; align-items: center; gap: 2px; padding: 6px 0; border-radius: 10px; background: var(--panel); text-transform: capitalize; }
.citybox { position: absolute; left: 10px; right: 10px; top: 10px; z-index: 5; padding: 10px; gap: 6px; border-radius: 14px; background: var(--glass-strong, #1b1b2b); border: 1px solid var(--border); box-shadow: 0 10px 30px rgba(0,0,0,.4); }
.cityopt { text-align: left; background: none; border: none; color: var(--text); font: inherit; padding: 6px 8px; border-radius: 8px; cursor: pointer; }
.cityopt:hover { background: var(--panel); }
.rings { display: grid; grid-template-columns: repeat(3, 1fr); gap: 6px; }
.pool { display: flex; flex-direction: column; gap: 6px; }
.net { gap: 24px; }
.small-v { font-size: 16px; }
.stat .k { display: inline-flex; align-items: center; gap: 4px; }
</style>

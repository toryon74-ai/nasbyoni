<template>
  <div class="app">
    <nav class="app-side">
      <button v-for="x in tabs" :key="x.id" class="nav" :class="{ active: tab === x.id }" @click="tab = x.id"><component :is="x.icon" :size="16" />{{ t(x.label) }}</button>
    </nav>
    <section class="app-main">
      <!-- ================= APERÇU ================= -->
      <template v-if="tab === 'overview'">
        <div class="toolbar"><h2>{{ t('Vue d’ensemble') }}</h2><div class="grow"></div><span class="small muted">{{ t('Allumé depuis {d}', { d: duration(s.uptime) }) }}</span></div>
        <div class="kpis">
          <div class="card kpi"><span class="k">CPU</span><span class="v">{{ (s.cpu_percent || 0).toFixed(0) }} %</span><span class="tiny muted">{{ avgMhz ? avgMhz + ' MHz' : '' }}</span></div>
          <div class="card kpi"><span class="k">{{ t('Temp. CPU') }}</span><span class="v" :class="tempClass(s.cpu_temp)">{{ s.cpu_temp ? s.cpu_temp.toFixed(0) + ' °C' : '—' }}</span><span class="tiny muted">{{ t('max {v}', { v: maxTemp ? maxTemp.toFixed(0) + ' °C' : '—' }) }}</span></div>
          <div class="card kpi"><span class="k">{{ t('Mémoire') }}</span><span class="v">{{ pct(s.mem_used, s.mem_total) }} %</span><span class="tiny muted">{{ bytes(s.mem_used) }} / {{ bytes(s.mem_total) }}</span></div>
          <div class="card kpi"><span class="k">{{ t('Consommation CPU') }}</span><span class="v">{{ s.power_w != null ? s.power_w.toFixed(1) + ' W' : '—' }}</span><span class="tiny muted">RAPL</span></div>
          <div class="card kpi" v-for="g in hw?.gpus || []" :key="g.address"><span class="k">GPU · {{ g.vendor }}</span><span class="v">{{ g.util != null ? Math.round(g.util) + ' %' : g.temp != null ? Math.round(g.temp) + ' °C' : '—' }}</span><span class="tiny muted ellipsis">{{ g.name }}</span></div>
          <div class="card kpi"><span class="k">{{ t('Réseau') }}</span><span class="v sm">↓ {{ rate(s.net_rx_rate) }}</span><span class="tiny muted">↑ {{ rate(s.net_tx_rate) }}</span></div>
          <div class="card kpi"><span class="k">{{ t('Disques') }}</span><span class="v sm">R {{ rate(last.disk_r) }}</span><span class="tiny muted">W {{ rate(last.disk_w) }}</span></div>
          <div class="card kpi"><span class="k">{{ t('Charge') }}</span><span class="v sm">{{ (s.load || []).map((x) => x.toFixed(2)).join(' · ') }}</span><span class="tiny muted">{{ t('{n} processus', { n: hw?.counts?.processes ?? '—' }) }}</span></div>
          <div class="card kpi"><span class="k">Docker / VM</span><span class="v sm">{{ hw?.counts?.containers ?? '—' }} / {{ hw?.counts?.vms_running ?? '—' }}</span><span class="tiny muted">{{ t('conteneurs / VM actives') }}</span></div>
        </div>
        <div class="charts">
          <div class="card col"><div class="row between"><h4>CPU %</h4></div><Spark :points="hist('cpu')" :max="100" color="#7c5cff" :height="90" /></div>
          <div class="card col"><div class="row between"><h4>{{ t('Température CPU') }}</h4><span class="tiny muted">°C</span></div><Spark :points="hist('temp')" :max="100" color="#ff7a59" :height="90" /></div>
          <div class="card col"><div class="row between"><h4>{{ t('Mémoire') }} %</h4></div><Spark :points="hist('mem')" :max="100" color="#00c2ff" :height="90" /></div>
          <div class="card col"><div class="row between"><h4>{{ t('Consommation') }}</h4><span class="tiny muted">W</span></div><Spark :points="hist('power')" color="#ffb547" :height="90" /></div>
          <div class="card col"><div class="row between"><h4>{{ t('Réseau') }}</h4><span class="tiny muted">↓ vert · ↑ orange</span></div><Spark :points="hist('rx')" color="#2fd18b" :height="44" /><Spark :points="hist('tx')" color="#ffb547" :height="44" /></div>
          <div class="card col"><div class="row between"><h4>{{ t('Disques') }}</h4><span class="tiny muted">{{ t('lecture · écriture') }}</span></div><Spark :points="hist('disk_r')" color="#4aa8ff" :height="44" /><Spark :points="hist('disk_w')" color="#e056fd" :height="44" /></div>
        </div>
      </template>

      <!-- ================= PROCESSEUR ================= -->
      <template v-if="tab === 'cpu' && st">
        <h2>{{ st.cpu.model || t('Processeur') }}</h2>
        <div class="specs">
          <div class="spec"><span>{{ t('Fabricant') }}</span><b>{{ st.cpu.vendor }}</b></div>
          <div class="spec"><span>{{ t('Cœurs / threads') }}</span><b>{{ st.cpu.cores }} / {{ st.cpu.threads }}</b></div>
          <div class="spec"><span>{{ t('Sockets') }}</span><b>{{ st.cpu.sockets }}</b></div>
          <div class="spec"><span>{{ t('Fréquence') }}</span><b>{{ st.cpu.min_mhz ? Math.round(st.cpu.min_mhz) : '?' }} – {{ st.cpu.max_mhz ? Math.round(st.cpu.max_mhz) : '?' }} MHz</b></div>
          <div class="spec"><span>{{ t('Fréquence actuelle (moy.)') }}</span><b>{{ avgMhz || '—' }} MHz</b></div>
          <div class="spec"><span>{{ t('Caches') }}</span><b>L1 {{ st.cpu.l1d }} · L2 {{ st.cpu.l2 }} · L3 {{ st.cpu.l3 }}</b></div>
          <div class="spec"><span>{{ t('Virtualisation') }}</span><b>{{ st.cpu.virtualization || t('non détectée') }}</b></div>
          <div class="spec"><span>{{ t('Instructions') }}</span><b>{{ ['aes', 'avx2', 'avx512'].filter((k) => st.cpu[k]).map((k) => k.toUpperCase()).join(' · ') || '—' }}</b></div>
          <div class="spec"><span>{{ t('Gouverneur') }}</span><b>{{ st.cpu.governor || '—' }} <span class="muted">({{ st.cpu.driver }})</span></b></div>
          <div class="spec"><span>Microcode</span><b class="mono">{{ st.cpu.microcode || '—' }}</b></div>
        </div>
        <div class="card col">
          <h4>{{ t('Charge et fréquence par cœur') }}</h4>
          <div class="cores">
            <div v-for="(c, i) in s.cpu_cores || []" :key="i" class="core">
              <span class="tiny faint">{{ s.cpu_mhz?.[i] ? Math.round(s.cpu_mhz[i]) : '' }}</span>
              <div class="barbox"><div class="bar" :style="{ height: Math.max(2, c) + '%' }"></div></div>
              <span class="tiny faint">{{ i }}</span>
            </div>
          </div>
        </div>
        <div class="card col" v-if="cpuChips.length"><h4>{{ t('Températures du processeur') }}</h4><TempList :chips="cpuChips" /></div>
      </template>

      <!-- ================= MÉMOIRE ================= -->
      <template v-if="tab === 'mem'">
        <h2>{{ t('Mémoire') }}</h2>
        <div class="kpis">
          <div class="card kpi"><span class="k">{{ t('Utilisée') }}</span><span class="v">{{ bytes(s.mem_used) }}</span><span class="tiny muted">{{ pct(s.mem_used, s.mem_total) }} %</span></div>
          <div class="card kpi"><span class="k">{{ t('Totale') }}</span><span class="v">{{ bytes(s.mem_total) }}</span></div>
          <div class="card kpi"><span class="k">{{ t('Cache') }}</span><span class="v">{{ bytes(s.mem_cached) }}</span></div>
          <div class="card kpi"><span class="k">Swap</span><span class="v">{{ bytes(s.swap_used) }}</span><span class="tiny muted">/ {{ bytes(s.swap_total) }}</span></div>
        </div>
        <div class="card col"><h4>{{ t('Historique') }}</h4><Spark :points="hist('mem')" :max="100" color="#00c2ff" :height="100" /></div>
        <div class="card col">
          <h4>{{ t('Barrettes') }}</h4>
          <div v-if="!st || !st.memory_modules.length" class="small muted">{{ t('Informations indisponibles (dmidecode).') }}</div>
          <div v-else class="table-wrap"><table class="table small">
            <thead><tr><th>{{ t('Emplacement') }}</th><th>{{ t('Taille') }}</th><th>Type</th><th>{{ t('Vitesse') }}</th><th>{{ t('Fabricant') }}</th><th>{{ t('Référence') }}</th><th>ECC</th></tr></thead>
            <tbody><tr v-for="m in st.memory_modules" :key="m.slot + m.bank" :class="{ faint: m.empty }">
              <td>{{ m.slot }} <span class="tiny faint">{{ m.bank }}</span></td><td><b>{{ m.empty ? t('vide') : m.size }}</b></td><td>{{ m.empty ? '' : m.type }} {{ m.form }}</td>
              <td>{{ m.configured_speed || m.speed }}</td><td>{{ m.manufacturer }}</td><td class="mono tiny">{{ m.part }}</td><td>{{ m.empty ? '' : m.ecc ? '✓' : '—' }}</td></tr></tbody>
          </table></div>
        </div>
      </template>

      <!-- ================= GPU ================= -->
      <template v-if="tab === 'gpu'">
        <h2>{{ t('Cartes graphiques') }}</h2>
        <div v-if="!hw?.gpus?.length" class="empty"><MonitorSmartphone :size="40" />{{ t('Aucune carte graphique détectée') }}</div>
        <div v-for="g in hw?.gpus || []" :key="g.address" class="card col">
          <div class="row between wrap"><div><h3>{{ g.name }}</h3><span class="tiny muted mono">{{ g.address }} · {{ t('pilote') }} {{ g.driver || '—' }}{{ g.driver_version ? ' ' + g.driver_version : '' }}</span></div>
            <span v-if="g.passthrough" class="badge warn">{{ t('passée à une VM (vfio)') }}</span><span v-else class="badge">{{ g.vendor }}</span></div>
          <div class="kpis">
            <div class="card kpi"><span class="k">{{ t('Utilisation') }}</span><span class="v">{{ g.util != null ? Math.round(g.util) + ' %' : '—' }}</span></div>
            <div class="card kpi"><span class="k">{{ t('Température') }}</span><span class="v" :class="tempClass(g.temp)">{{ g.temp != null ? Math.round(g.temp) + ' °C' : '—' }}</span></div>
            <div class="card kpi"><span class="k">VRAM</span><span class="v sm">{{ g.vram_total ? bytes(g.vram_used) + ' / ' + bytes(g.vram_total) : '—' }}</span></div>
            <div class="card kpi"><span class="k">{{ t('Fréquence') }}</span><span class="v sm">{{ g.freq_mhz ? Math.round(g.freq_mhz) + ' MHz' : '—' }}</span><span class="tiny muted">{{ g.max_freq_mhz ? 'max ' + Math.round(g.max_freq_mhz) + ' MHz' : '' }}</span></div>
            <div class="card kpi"><span class="k">{{ t('Consommation') }}</span><span class="v sm">{{ g.power != null ? Number(g.power).toFixed(1) + ' W' : '—' }}</span><span class="tiny muted">{{ g.power_limit ? '/ ' + g.power_limit + ' W' : '' }}</span></div>
            <div class="card kpi"><span class="k">{{ t('Ventilateur') }}</span><span class="v sm">{{ g.fan_rpm ? g.fan_rpm + ' tr/min' : g.fan_percent != null ? g.fan_percent + ' %' : '—' }}</span></div>
          </div>
        </div>
        <div class="notice info small"><Info :size="16" />{{ t('NVIDIA : les mesures détaillées demandent le pilote NVIDIA (nvidia-smi). Intel / AMD : lues directement depuis le noyau.') }}</div>
      </template>

      <!-- ================= CAPTEURS ================= -->
      <template v-if="tab === 'sensors'">
        <h2>{{ t('Températures, ventilateurs, tensions') }}</h2>
        <div v-if="!hw?.sensors?.length" class="empty"><Thermometer :size="40" />{{ t('Aucune sonde exposée par le matériel') }}</div>
        <div class="chips">
          <div v-for="c in hw?.sensors || []" :key="c.chip + c.device" class="card col">
            <div class="row between"><b>{{ chipLabel(c) }}</b><span class="badge">{{ c.chip }}</span></div>
            <TempList v-if="c.temps.length" :chips="[c]" />
            <div v-for="f in c.fans" :key="f.label" class="row between small"><span class="muted"><Fan :size="13" /> {{ f.label }}</span><b>{{ f.rpm }} tr/min</b></div>
            <div v-for="v in c.volts" :key="v.label" class="row between small"><span class="muted"><Zap :size="13" /> {{ v.label }}</span><b>{{ v.value.toFixed(3) }} V</b></div>
            <div v-for="p in c.power" :key="p.label" class="row between small"><span class="muted"><Plug :size="13" /> {{ p.label }}</span><b>{{ p.value.toFixed(1) }} W</b></div>
          </div>
          <div v-if="diskTemps.length" class="card col">
            <div class="row between"><b>{{ t('Disques (SMART)') }}</b><span class="badge">smartctl</span></div>
            <div v-for="d in diskTemps" :key="d.name" class="row between small"><span class="muted"><HardDrive :size="13" /> {{ d.model }} <span class="mono tiny">{{ d.name }}</span></span>
              <b :class="tempClass(d.health.temp, 50, 60)">{{ d.health.asleep ? t('en veille') : d.health.temp + ' °C' }}</b></div>
          </div>
        </div>
      </template>

      <!-- ================= DISQUES ================= -->
      <template v-if="tab === 'disks'">
        <h2>{{ t('Disques') }}</h2>
        <div class="table-wrap"><table class="table small">
          <thead><tr><th>{{ t('Disque') }}</th><th>{{ t('Taille') }}</th><th>{{ t('Santé') }}</th><th>{{ t('Temp.') }}</th><th>{{ t('Heures') }}</th><th>{{ t('Lecture') }}</th><th>{{ t('Écriture') }}</th><th>{{ t('Usage') }}</th></tr></thead>
          <tbody><tr v-for="d in hw?.disks || []" :key="d.name">
            <td><b>{{ d.model }}</b><div class="mono tiny muted">/dev/{{ d.name }} · {{ d.kind.toUpperCase() }}{{ d.health.interface ? ' · ' + d.health.interface : '' }}{{ d.health.rpm ? ' · ' + d.health.rpm + ' tr/min' : '' }}</div></td>
            <td>{{ bytes(d.size) }}</td>
            <td><span class="badge" :class="d.health.passed === false ? 'danger' : d.health.passed ? 'ok' : ''">{{ d.health.passed === false ? t('ÉCHEC') : d.health.passed ? 'OK' : d.health.asleep ? t('en veille') : '—' }}</span>
              <span v-if="d.health.wear != null" class="tiny muted"> {{ t('usure {p} %', { p: d.health.wear }) }}</span></td>
            <td :class="tempClass(d.health.temp, 50, 60)">{{ d.health.temp != null ? d.health.temp + ' °C' : '—' }}</td>
            <td>{{ d.health.hours ?? '—' }}</td>
            <td>{{ rate(io(d.name).read) }}</td><td>{{ rate(io(d.name).write) }}</td>
            <td><span v-if="d.system" class="badge accent">{{ t('Système') }}</span><span v-else-if="d.pool" class="badge info">{{ d.pool }}</span></td>
          </tr></tbody></table></div>
        <div class="card col" v-if="mdIo.length"><h4>{{ t('Volumes RAID') }}</h4>
          <div v-for="m in mdIo" :key="m.name" class="row between small"><span class="mono">{{ m.name }}</span><span>R {{ rate(m.read) }} · W {{ rate(m.write) }}</span></div></div>
      </template>

      <!-- ================= RÉSEAU ================= -->
      <template v-if="tab === 'net'">
        <h2>{{ t('Réseau') }}</h2>
        <SpeedTest />
        <div class="table-wrap"><table class="table small">
          <thead><tr><th>{{ t('Interface') }}</th><th>{{ t('Réception') }}</th><th>{{ t('Envoi') }}</th></tr></thead>
          <tbody><tr v-for="i in (s.ifaces || []).filter((x) => showVirt || !/^(docker|br-|virbr|vnet|tap|ifb)/.test(x.name))" :key="i.name">
            <td class="mono">{{ i.name }}</td><td>{{ rate(i.read) }}</td><td>{{ rate(i.write) }}</td></tr></tbody></table></div>
        <label class="check small"><input type="checkbox" v-model="showVirt" />{{ t('Afficher les interfaces virtuelles (Docker, VM)') }}</label>
        <div class="card col"><h4>{{ t('Débit total') }}</h4><Spark :points="hist('rx')" color="#2fd18b" :height="70" /><Spark :points="hist('tx')" color="#ffb547" :height="70" /></div>
      </template>

      <!-- ================= PROCESSUS ================= -->
      <template v-if="tab === 'procs'">
        <h2>{{ t('Processus') }}</h2>
        <div class="table-wrap"><table class="table small">
          <thead><tr><th>PID</th><th>{{ t('Nom') }}</th><th>{{ t('Utilisateur') }}</th><th>CPU</th><th>RAM</th><th>{{ t('Mémoire') }}</th><th>{{ t('Durée') }}</th></tr></thead>
          <tbody><tr v-for="p in hw?.processes || []" :key="p.pid"><td class="mono">{{ p.pid }}</td><td><b>{{ p.name }}</b></td><td class="muted">{{ p.user }}</td>
            <td>{{ p.cpu.toFixed(1) }} %</td><td>{{ p.mem.toFixed(1) }} %</td><td>{{ bytes(p.rss) }}</td><td class="muted">{{ duration(p.uptime) }}</td></tr></tbody></table></div>
        <div class="card col" v-if="dstats.length"><h4>{{ t('Conteneurs Docker') }}</h4>
          <div class="table-wrap"><table class="table small"><thead><tr><th>{{ t('Nom') }}</th><th>CPU</th><th>{{ t('Mémoire') }}</th><th>{{ t('Réseau') }}</th><th>{{ t('Disque') }}</th></tr></thead>
            <tbody><tr v-for="d in dstats" :key="d.ID"><td>{{ d.Name }}</td><td>{{ d.CPUPerc }}</td><td>{{ d.MemUsage }}</td><td>{{ d.NetIO }}</td><td>{{ d.BlockIO }}</td></tr></tbody></table></div></div>
      </template>

      <!-- ================= CARTE MÈRE ================= -->
      <template v-if="tab === 'board' && st">
        <h2>{{ t('Machine') }}</h2>
        <div class="specs">
          <div class="spec"><span>{{ t('Fabricant') }}</span><b>{{ st.board.system_vendor || '—' }}</b></div>
          <div class="spec"><span>{{ t('Modèle') }}</span><b>{{ st.board.system_product || '—' }} {{ st.board.system_version }}</b></div>
          <div class="spec"><span>{{ t('Carte mère') }}</span><b>{{ st.board.board_vendor }} {{ st.board.board_name }} {{ st.board.board_version }}</b></div>
          <div class="spec"><span>BIOS</span><b>{{ st.board.bios_vendor }} {{ st.board.bios_version }} <span class="muted">({{ st.board.bios_date }})</span></b></div>
          <div class="spec"><span>{{ t('Démarrage') }}</span><b>{{ st.board.boot_mode }}</b></div>
          <div class="spec"><span>{{ t('Système') }}</span><b>nasbyoni {{ st.os }} · Linux {{ st.kernel }}</b></div>
          <div class="spec"><span>{{ t('Démarré le') }}</span><b>{{ date(hw.boot_time) }}</b></div>
          <div class="spec"><span>{{ t('Processeur') }}</span><b>{{ st.cpu.model }}</b></div>
          <div class="spec"><span>{{ t('Mémoire') }}</span><b>{{ bytes(s.mem_total) }} · {{ st.memory_modules.filter((m) => !m.empty).length }} / {{ st.memory_modules.length }} {{ t('emplacements') }}</b></div>
          <div class="spec"><span>GPU</span><b>{{ (hw.gpus || []).map((g) => g.name).join(' · ') || '—' }}</b></div>
        </div>
      </template>
    </section>
  </div>
</template>

<script setup>
import { computed, defineComponent, h, onMounted, onUnmounted, ref } from 'vue'
import {
  LayoutDashboard, Cpu, MemoryStick, MonitorSmartphone, Thermometer, HardDrive, Network, ListTree, CircuitBoard,
  Fan, Zap, Plug, Info,
} from 'lucide-vue-next'
import { api, bytes, rate, pct, duration, date } from '../api'
import { t } from '../i18n'
import Spark from '../components/Spark.vue'
import SpeedTest from '../components/SpeedTest.vue'

const tabs = [
  { id: 'overview', label: 'Vue d’ensemble', icon: LayoutDashboard },
  { id: 'cpu', label: 'Processeur', icon: Cpu },
  { id: 'mem', label: 'Mémoire', icon: MemoryStick },
  { id: 'gpu', label: 'Carte graphique', icon: MonitorSmartphone },
  { id: 'sensors', label: 'Capteurs', icon: Thermometer },
  { id: 'disks', label: 'Disques', icon: HardDrive },
  { id: 'net', label: 'Réseau', icon: Network },
  { id: 'procs', label: 'Processus', icon: ListTree },
  { id: 'board', label: 'Machine', icon: CircuitBoard },
]
const tab = ref('overview')
const s = ref({})
const hw = ref(null)
const dstats = ref([])
const showVirt = ref(false)
const st = computed(() => hw.value?.static)
const last = computed(() => (s.value.history || []).slice(-1)[0] || {})
const hist = (k) => (s.value.history || []).map((x) => x[k] || 0)
const avgMhz = computed(() => (s.value.cpu_mhz?.length ? Math.round(s.value.cpu_mhz.reduce((a, b) => a + b, 0) / s.value.cpu_mhz.length) : 0))
const allTemps = computed(() => (hw.value?.sensors || []).flatMap((c) => c.temps.map((x) => x.value)))
const maxTemp = computed(() => (allTemps.value.length ? Math.max(...allTemps.value) : 0))
const cpuChips = computed(() => (hw.value?.sensors || []).filter((c) => c.kind === 'cpu'))
const diskTemps = computed(() => (hw.value?.disks || []).filter((d) => d.health.temp != null || d.health.asleep))
const io = (n) => (s.value.disks_io || []).find((d) => d.name === n) || {}
const mdIo = computed(() => (s.value.disks_io || []).filter((d) => d.name.startsWith('md')))
const tempClass = (v, w = 70, c = 85) => (v == null ? '' : v >= c ? 'danger-text' : v >= w ? 'warn-text' : 'ok-text')
const chipLabel = (c) => ({ cpu: t('Processeur'), gpu: t('Carte graphique'), disk: t('Disque'), board: t('Carte mère'), network: t('Carte réseau'), battery: t('Batterie') })[c.kind] || c.chip

// petite liste de températures avec barre (seuils max / critique)
const TempList = defineComponent({
  props: { chips: Array },
  setup(p) {
    return () => h('div', { class: 'tlist' }, p.chips.flatMap((c) => c.temps.map((x) => {
      const crit = x.crit || 100
      const w = Math.min(100, (x.value / crit) * 100)
      const cls = x.value >= (x.crit || 95) ? 'danger' : x.value >= (x.max || 80) ? 'warn' : ''
      return h('div', { class: 'trow' }, [
        h('span', { class: 'tl muted small ellipsis' }, x.label),
        h('div', { class: 'progress ' + cls, style: 'flex:1' }, [h('div', { style: `width:${w}%` })]),
        h('b', { class: 'small tv' }, x.value.toFixed(0) + ' °C'),
      ])
    })))
  },
})

let t1, t2
async function load() { try { s.value = await api.get('/system/stats') } catch { /* */ } }
async function loadHw() {
  try { hw.value = await api.get('/system/hardware') } catch { /* */ }
  if (tab.value === 'procs') api.get('/docker/stats').then((d) => (dstats.value = d)).catch(() => {})
}
onMounted(() => { load(); loadHw(); t1 = setInterval(load, 2000); t2 = setInterval(loadHw, 5000) })
onUnmounted(() => { clearInterval(t1); clearInterval(t2) })
</script>

<style scoped>
.kpis { display: grid; grid-template-columns: repeat(auto-fill, minmax(165px, 1fr)); gap: 10px; }
.kpi { display: flex; flex-direction: column; gap: 3px; padding: 14px; min-width: 0; }
.kpi .k { font-size: 12px; color: var(--muted); font-weight: 600; }
.kpi .v { font-size: 24px; font-weight: 700; letter-spacing: -0.02em; }
.kpi .v.sm { font-size: 16px; }
.charts { display: grid; grid-template-columns: repeat(auto-fill, minmax(320px, 1fr)); gap: 12px; }
.specs { display: grid; grid-template-columns: repeat(auto-fill, minmax(300px, 1fr)); gap: 8px; }
.spec { display: flex; flex-direction: column; gap: 3px; padding: 12px 14px; border-radius: 12px; background: var(--panel); border: 1px solid var(--border); }
.spec span { font-size: 12px; color: var(--muted); }
.cores { display: flex; gap: 6px; height: 150px; align-items: stretch; }
.core { flex: 1; display: flex; flex-direction: column; align-items: center; gap: 4px; min-width: 0; }
.barbox { flex: 1; width: 100%; display: flex; align-items: flex-end; background: var(--panel); border-radius: 6px; overflow: hidden; }
.bar { width: 100%; border-radius: 6px 6px 2px 2px; background: linear-gradient(180deg, var(--accent), var(--accent-2)); transition: height .5s; }
.chips { display: grid; grid-template-columns: repeat(auto-fill, minmax(320px, 1fr)); gap: 12px; align-items: start; }
:deep(.tlist) { display: flex; flex-direction: column; gap: 8px; }
:deep(.trow) { display: flex; align-items: center; gap: 10px; }
:deep(.tl) { width: 130px; flex: none; }
:deep(.tv) { width: 52px; text-align: right; }
</style>

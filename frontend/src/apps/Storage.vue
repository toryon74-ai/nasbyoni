<template>
  <div class="app">
    <nav class="app-side">
      <button class="nav" :class="{ active: tab === 'pools' }" @click="tab = 'pools'"><Layers :size="17" />{{ t('Volumes') }}<span class="count">{{ pools.length - 1 }}</span></button>
      <button class="nav" :class="{ active: tab === 'disks' }" @click="tab = 'disks'"><HardDrive :size="17" />{{ t('Disques') }}<span class="count">{{ disks.length }}</span></button>
      <button class="nav" :class="{ active: tab === 'create' }" @click="tab = 'create'; selected = []"><PlusCircle :size="17" />{{ t('Nouveau volume') }}</button>
      <button class="nav" :class="{ active: tab === 'cache' }" @click="tab = 'cache'"><Zap :size="17" />{{ t('Cache SSD / RAM') }}</button>
      <button class="nav" :class="{ active: tab === 'quotas' }" @click="tab = 'quotas'"><PieChart :size="17" />{{ t('Quotas') }}</button>
      <button class="nav" :class="{ active: tab === 'power' }" @click="tab = 'power'"><Moon :size="17" />{{ t('Veille') }}</button>
      <div class="sep"></div>
      <div class="tiny faint" style="padding: 6px 10px; line-height: 1.5">{{ t('Nombre de disques illimité. Les RAID peuvent changer de niveau sans perte (1→5, 5→6, 6→5, 0→5) et être agrandis à tout moment.') }}</div>
    </nav>

    <section class="app-main">
      <!-- ================= VOLUMES ================= -->
      <template v-if="tab === 'pools'">
        <div class="toolbar"><h2>{{ t('Volumes') }}</h2><div class="grow"></div>
          <button class="btn sm" @click="load"><RefreshCw :size="14" />{{ t('Actualiser') }}</button>
          <button class="btn primary sm" @click="tab = 'create'"><Plus :size="14" />{{ t('Nouveau volume') }}</button>
        </div>
        <div v-for="p in pools" :key="p.name" class="card pool">
          <div class="row between wrap">
            <div class="row">
              <div class="app-icon md" :style="{ background: p.kind === 'system' ? 'linear-gradient(135deg,#8e9eab,#5f6c7b)' : 'linear-gradient(135deg,#5b7cfa,#4ad3ff)' }"><Database :size="22" /></div>
              <div>
                <h3>{{ p.kind === 'system' ? t('Système (DATA)') : p.name }}</h3>
                <div class="row small muted wrap" style="gap: 6px">
                  <span class="badge info">{{ kindLabel(p) }}</span>
                  <span class="badge">{{ p.fs }}</span>
                  <span class="mono tiny">{{ p.mountpoint }}</span>
                  <span v-if="p.kind !== 'system' && !p.mounted" class="badge danger">{{ t('non monté') }}</span>
                  <span v-if="p.raid" class="badge" :class="raidClass(p.raid)">{{ p.raid.state || '—' }}</span>
                </div>
              </div>
            </div>
            <div v-if="p.kind !== 'system'" class="row wrap">
              <button v-if="p.kind === 'raid'" class="btn sm primary" @click="openMigrate(p)"><Shuffle :size="14" />{{ t('Changer le RAID') }}</button>
              <button v-if="p.kind !== 'single'" class="btn sm" @click="openAdd(p)"><Plus :size="14" />{{ t('Ajouter des disques') }}</button>
              <button v-if="p.kind === 'raid'" class="btn sm" @click="openReplace(p)"><Replace :size="14" />{{ t('Remplacer un disque') }}</button>
              <button v-if="p.kind === 'raid'" class="btn sm" @click="maint(p, 'check')"><ShieldCheck :size="14" />{{ t('Vérifier') }}</button>
              <button class="btn sm" :disabled="bench[p.name] === 'run'" @click="benchPool(p)"><Gauge :size="14" />{{ t('Tester la vitesse') }}</button>
              <button class="btn sm danger" @click="removePool(p)"><Trash2 :size="14" /></button>
            </div>
          </div>
          <div class="usage">
            <div class="row between small"><span>{{ bytes(p.used) }} {{ t('utilisés') }}</span><span class="muted">{{ bytes(p.size - p.used) }} {{ t('libres sur') }} {{ bytes(p.size) }}</span></div>
            <div class="progress" :class="{ warn: pctOf(p) > 80, danger: pctOf(p) > 92 }"><div :style="{ width: pctOf(p) + '%' }"></div></div>
          </div>
          <div v-if="p.kind !== 'system'" class="caps">
            <div><span class="k">{{ t('Capacité brute (avant RAID)') }}</span><b>{{ bytes(p.raw) }}</b></div>
            <div><span class="k">{{ t('Capacité utile (après RAID)') }}</span><b>{{ bytes(p.usable_theory || p.size) }}</b></div>
            <div><span class="k">{{ t('Protection') }}</span><b>{{ p.raid ? t('{n} disque(s) peuvent tomber en panne', { n: p.tolerance }) : t('aucune') }}</b></div>
            <div v-if="p.cache"><span class="k">{{ t('Cache SSD') }}</span><b class="ok-text">{{ p.cache.mode === 'writeback' ? t('lecture + écriture') : t('lecture') }}<template v-if="p.cache_stats"> · {{ Math.round(p.cache_stats.read_hit_pct) }} % {{ t('de succès') }}</template></b></div>
            <div v-if="bench[p.name] && bench[p.name] !== 'run'"><span class="k">{{ t('Vitesse mesurée') }}</span><b>↑ {{ bytes(bench[p.name].write) }}/s · ↓ {{ bytes(bench[p.name].read) }}/s</b></div>
            <div v-if="bench[p.name] === 'run'"><span class="k">{{ t('Vitesse mesurée') }}</span><b><span class="spinner"></span></b></div>
          </div>
          <div v-if="p.raid && (p.raid.sync_percent != null || (p.raid.sync_action && p.raid.sync_action !== 'idle'))" class="notice warn small">
            <RefreshCw :size="16" class="spin" />
            <div style="flex: 1">
              <b>{{ syncLabel(p.raid.sync_action) }}</b> — {{ p.raid.sync_percent ?? '…' }} %
              <span class="muted"> · {{ p.raid.sync_speed }} · {{ t('reste') }} {{ p.raid.sync_eta }}</span>
              <div class="progress" style="margin-top: 6px"><div :style="{ width: (p.raid.sync_percent || 0) + '%' }"></div></div>
            </div>
          </div>
          <div v-if="p.raid && p.raid.failed > 0" class="notice danger small"><AlertTriangle :size="16" />{{ t('Un disque est en panne : remplacez-le pour retrouver la protection.') }}</div>
          <div v-if="p.devices && p.devices.length" class="members">
            <div v-for="d in p.devices" :key="d" class="member">
              <HardDrive :size="15" />
              <span class="mono small">{{ d }}</span>
              <span class="tiny muted">{{ diskLabel(d) }}</span>
              <span class="badge right" :class="memberClass(p, d)">{{ memberState(p, d) }}</span>
            </div>
          </div>
        </div>
      </template>

      <!-- ================= DISQUES ================= -->
      <template v-if="tab === 'disks'">
        <div class="toolbar"><h2>{{ t('Disques') }}</h2><div class="grow"></div><button class="btn sm" @click="load"><RefreshCw :size="14" />{{ t('Actualiser') }}</button></div>
        <div class="table-wrap">
          <table class="table">
            <thead><tr><th>{{ t('Disque') }}</th><th>{{ t('Type') }}</th><th>{{ t('Taille') }}</th><th>{{ t('Utilisation') }}</th><th>{{ t('Lecture') }}</th><th>{{ t('Écriture') }}</th><th>{{ t('Temp.') }}</th><th>{{ t('Santé') }}</th><th></th></tr></thead>
            <tbody>
              <tr v-for="d in disks" :key="d.path">
                <td><div><b>{{ d.model }}</b></div><div class="mono tiny muted">{{ d.path }} · {{ d.serial }}</div></td>
                <td><span class="badge">{{ d.kind.toUpperCase() }}</span></td>
                <td>{{ bytes(d.size) }}</td>
                <td>
                  <span v-if="d.system" class="badge accent">{{ t('Système') }}</span>
                  <span v-else-if="d.pool" class="badge info">{{ d.pool }}</span>
                  <span v-else-if="d.partitions.length" class="badge warn">{{ t('Données existantes') }}</span>
                  <span v-else class="badge ok">{{ t('Libre') }}</span>
                </td>
                <td class="mono small">{{ rate(d.name, 'read') }}</td>
                <td class="mono small">{{ rate(d.name, 'write') }}<div v-if="benchD[d.name] && benchD[d.name] !== 'run'" class="tiny faint">{{ t('max lecture') }} {{ bytes(benchD[d.name].read) }}/s</div></td>
                <td><span v-if="smart[d.name] && smart[d.name].temperature != null" :class="tempClass(smart[d.name].temperature)">{{ smart[d.name].temperature }} °C</span><span v-else class="faint">—</span></td>
                <td>
                  <span v-if="smart[d.name]" class="badge" :class="healthClass(smart[d.name])">{{ healthLabel(smart[d.name]) }}</span>
                  <div v-if="smart[d.name] && smart[d.name].self_test && smart[d.name].self_test.running" class="tiny warn-text">{{ t('test en cours') }} · {{ 100 - smart[d.name].self_test.remaining_percent }} %</div>
                </td>
                <td class="actions">
                  <button class="btn sm" :disabled="benchD[d.name] === 'run'" :title="t('Mesure la vitesse de lecture (sans rien écrire)')" @click="benchDisk(d)"><span v-if="benchD[d.name] === 'run'" class="spinner"></span><Gauge v-else :size="14" /></button>
                  <button class="btn sm" @click="showSmart(d)"><Stethoscope :size="14" />{{ t('Santé') }}</button>
                  <button v-if="!d.system && !d.pool" class="btn sm danger" @click="wipe(d)">{{ t('Effacer') }}</button>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </template>

      <!-- ================= CRÉATION ================= -->
      <template v-if="tab === 'create'">
        <h2>{{ t('Nouveau volume') }}</h2>
        <div class="card col">
          <h4>1 · {{ t('Choisissez les disques') }}</h4>
          <div v-if="!freeDisks.length" class="notice warn">{{ t("Aucun disque libre. Branchez un disque ou effacez-en un dans l'onglet Disques.") }}</div>
          <div class="disk-pick">
            <label v-for="d in freeDisks" :key="d.path" class="card hover dp" :class="{ sel: selected.includes(d.path) }">
              <input type="checkbox" :value="d.path" v-model="selected" @change="advise" />
              <HardDrive :size="22" />
              <div class="col" style="gap: 2px; min-width: 0">
                <b class="ellipsis">{{ d.model }}</b>
                <span class="tiny muted mono">{{ d.path }} · {{ bytes(d.size) }} · {{ d.kind.toUpperCase() }}</span>
                <span v-if="d.partitions.length" class="tiny warn-text">{{ t('contient des données (seront effacées)') }}</span>
              </div>
            </label>
          </div>
        </div>
        <div v-if="selected.length" class="card col">
          <h4>2 · {{ t('Choisissez le mode') }} — {{ t('{n} disque(s) sélectionné(s)', { n: selected.length }) }} · {{ t('capacité brute') }} {{ bytes(rawSel) }}</h4>
          <div class="options">
            <button v-for="o in options" :key="o.label" class="card hover opt" :class="{ sel: choice && choice.label === o.label, dis: !o.possible }" :disabled="!o.possible" @click="choice = o">
              <div class="row between"><b>{{ t(o.label) }}</b><span v-if="o.recommended" class="badge accent">{{ t('Conseillé') }}</span></div>
              <div class="big-num">{{ o.possible ? bytes(o.usable) : '—' }}</div>
              <div v-if="o.possible && rawSel" class="tiny muted">{{ t('{p} % de la capacité brute', { p: Math.round(o.usable / rawSel * 100) }) }}</div>
              <div class="tiny muted">{{ t('Tolérance aux pannes') }} : <b>{{ t(o.tolerance) }}</b> · {{ t('Vitesse') }} : {{ t(o.speed) }}</div>
              <div class="tiny faint">{{ t(o.note) }}</div>
              <div v-if="o.wasted > 0" class="tiny warn-text">{{ t('Place perdue (disques de tailles différentes)') }} : {{ bytes(o.wasted) }}</div>
              <div v-if="!o.possible" class="tiny danger-text">{{ t('Pas assez de disques') }}</div>
            </button>
          </div>
        </div>
        <div v-if="choice" class="card col">
          <h4>3 · {{ t('Nom et format') }}</h4>
          <div class="form cols-2">
            <div class="field"><label>{{ t('Nom du volume') }}</label><input class="input" v-model.trim="newName" placeholder="stockage" /></div>
            <div class="field"><label>{{ t('Système de fichiers') }}</label>
              <select class="select" v-model="newFs"><option value="ext4">ext4 ({{ t('conseillé') }})</option><option value="btrfs">Btrfs ({{ t('instantanés, compression') }})</option><option value="xfs">XFS ({{ t('gros fichiers') }})</option></select>
            </div>
          </div>
          <div class="notice danger small"><AlertTriangle :size="16" />{{ t('Tout le contenu des disques sélectionnés sera définitivement effacé.') }}</div>
          <div class="row"><div class="grow"></div><button class="btn primary" :disabled="!newName || busy" @click="createPool"><span v-if="busy" class="spinner"></span>{{ t('Créer le volume') }}</button></div>
        </div>
      </template>

      <CachePanel v-if="tab === 'cache'" :pools="pools" :disks="disks" @reload="load" />
      <QuotaPanel v-if="tab === 'quotas'" />
      <PowerPanel v-if="tab === 'power'" />
    </section>

    <!-- ============ migration RAID ============ -->
    <Modal v-if="mig" :title="t('Changer le niveau RAID de « {n} »', { n: mig.pool.name })" width="min(640px,96vw)" @close="mig = null">
      <div class="notice info small"><Info :size="16" />{{ t('Actuellement : RAID {l} sur {n} disques. La migration se fait à chaud, sans perte de données, mais peut durer plusieurs heures. Faites une sauvegarde avant si possible.', { l: mig.pool.level, n: mig.pool.devices.length }) }}</div>
      <div class="field"><label>{{ t('Nouveau niveau') }}</label>
        <div class="options small-opts">
          <button v-for="m in mig.pool.migrations" :key="m.to + m.min_add" class="card hover opt" :class="{ sel: mig.to === m.to }" @click="mig.to = m.to; mig.minAdd = m.min_add; planMig()">
            <b>{{ m.to === mig.pool.level ? t('Agrandir RAID {l}', { l: m.to }) : 'RAID ' + mig.pool.level + ' → RAID ' + m.to }}</b>
            <span class="tiny muted">{{ t(m.note) }}</span>
            <span class="tiny faint">{{ m.min_add ? t('{n} disque(s) en plus minimum', { n: m.min_add }) : t('aucun disque en plus') }}</span>
          </button>
        </div>
      </div>
      <div v-if="mig.to" class="field"><label>{{ t('Disques à ajouter') }}</label>
        <div v-if="!freeDisks.length" class="tiny warn-text">{{ t('Aucun disque libre') }}</div>
        <label v-for="d in freeDisks" :key="d.path" class="check"><input type="checkbox" :value="d.path" v-model="mig.add" @change="planMig" />{{ d.model }} <span class="mono tiny muted">{{ d.path }} · {{ bytes(d.size) }}</span></label>
      </div>
      <div v-if="mig.ba" class="ba">
        <div class="card col"><span class="tiny muted">{{ t('Avant') }}</span><b>RAID {{ mig.pool.level }} · {{ mig.ba.before.disks }} {{ t('disques') }}</b><span>{{ t('Brut') }} {{ bytes(mig.ba.before.raw) }}</span><span class="big-num">{{ bytes(mig.ba.before.usable) }}</span><span class="tiny">{{ t('Tolère {n} panne(s)', { n: mig.ba.before.tolerance }) }}</span></div>
        <ArrowRight :size="22" class="muted" />
        <div class="card col"><span class="tiny muted">{{ t('Après') }}</span><b>RAID {{ mig.to }} · {{ mig.ba.after.disks }} {{ t('disques') }}</b><span>{{ t('Brut') }} {{ bytes(mig.ba.after.raw) }}</span><span class="big-num" :class="mig.ba.after.usable >= mig.ba.before.usable ? 'ok-text' : 'warn-text'">{{ bytes(mig.ba.after.usable) }}</span><span class="tiny">{{ t('Tolère {n} panne(s)', { n: mig.ba.after.tolerance }) }}</span></div>
      </div>
      <div v-if="mig.plan" class="card col small">
        <b>{{ t('Étapes prévues') }}</b>
        <ol class="steps"><li v-for="(s, i) in mig.plan" :key="i">{{ stepLabel(s) }}</li></ol>
      </div>
      <div v-if="mig.err" class="notice danger small">{{ mig.err }}</div>
      <template #footer>
        <button class="btn" @click="mig = null">{{ t('Annuler') }}</button>
        <button class="btn primary" :disabled="!mig.plan || busy" @click="doMigrate">{{ t('Lancer la migration') }}</button>
      </template>
    </Modal>

    <!-- ajout -->
    <Modal v-if="addDlg" :title="t('Ajouter des disques à « {n} »', { n: addDlg.pool.name })" @close="addDlg = null">
      <label v-for="d in freeDisks" :key="d.path" class="check"><input type="checkbox" :value="d.path" v-model="addDlg.add" />{{ d.model }} <span class="mono tiny muted">{{ d.path }} · {{ bytes(d.size) }}</span></label>
      <label v-if="addDlg.pool.kind === 'raid'" class="check"><input type="checkbox" v-model="addDlg.spare" />{{ t('Ajouter comme disque de secours (prend le relais automatiquement en cas de panne)') }}</label>
      <template #footer>
        <button class="btn" @click="addDlg = null">{{ t('Annuler') }}</button>
        <button class="btn primary" :disabled="!addDlg.add.length || busy" @click="doAdd">{{ t('Ajouter') }}</button>
      </template>
    </Modal>

    <!-- remplacement -->
    <Modal v-if="repl" :title="t('Remplacer un disque')" @close="repl = null">
      <div class="field"><label>{{ t('Disque à remplacer') }}</label>
        <select class="select" v-model="repl.old"><option v-for="d in repl.pool.devices" :key="d" :value="d">{{ d }} — {{ memberState(repl.pool, d) }}</option></select></div>
      <div class="field"><label>{{ t('Nouveau disque') }}</label>
        <select class="select" v-model="repl.new"><option v-for="d in freeDisks" :key="d.path" :value="d.path">{{ d.model }} — {{ d.path }} ({{ bytes(d.size) }})</option></select></div>
      <div class="notice info small">{{ t("Si l'ancien disque fonctionne encore, le nouveau est reconstruit avant de le retirer (aucune perte de protection).") }}</div>
      <template #footer>
        <button class="btn" @click="repl = null">{{ t('Annuler') }}</button>
        <button class="btn primary" :disabled="!repl.old || !repl.new || busy" @click="doReplace">{{ t('Remplacer') }}</button>
      </template>
    </Modal>

    <!-- SMART -->
    <Modal v-if="smartDlg" :title="t('Santé de {m}', { m: smartDlg.disk.model })" width="min(720px,96vw)" @close="smartDlg = null">
      <div v-if="!smartDlg.data" class="row"><span class="spinner"></span></div>
      <template v-else>
        <div class="cards">
          <div class="card stat"><span class="k">{{ t('État') }}</span><span class="v" :class="smartDlg.data.passed === false ? 'danger-text' : 'ok-text'">{{ smartDlg.data.passed === false ? t('ÉCHEC') : smartDlg.data.passed ? t('Bon') : '—' }}</span></div>
          <div class="card stat"><span class="k">{{ t('Température') }}</span><span class="v">{{ smartDlg.data.temperature ?? '—' }} °C</span></div>
          <div class="card stat"><span class="k">{{ t('Heures de fonctionnement') }}</span><span class="v">{{ smartDlg.data.power_on_hours ?? '—' }}</span><span v-if="smartDlg.data.power_on_hours" class="tiny faint">≈ {{ (smartDlg.data.power_on_hours / 8760).toFixed(1) }} {{ t('ans') }}</span></div>
          <div class="card stat"><span class="k">{{ t('Secteurs réalloués') }}</span><span class="v" :class="smartDlg.data.reallocated > 0 ? 'warn-text' : ''">{{ smartDlg.data.reallocated ?? '—' }}</span></div>
          <div class="card stat"><span class="k">{{ t('Secteurs en attente') }}</span><span class="v" :class="smartDlg.data.pending > 0 ? 'danger-text' : ''">{{ smartDlg.data.pending ?? '—' }}</span></div>
        </div>
        <div class="card col small">
          <b>{{ t('Tests de santé') }}</b>
          <div class="row wrap">
            <button class="btn sm" :disabled="st && st.running" @click="smartTest('short')"><Stethoscope :size="14" />{{ t('Test rapide') }} <span class="tiny faint" v-if="st && st.short_minutes">(~{{ st.short_minutes }} min)</span></button>
            <button class="btn sm" :disabled="st && st.running" @click="smartTest('long')"><Microscope :size="14" />{{ t('Test approfondi') }} <span class="tiny faint" v-if="st && st.long_minutes">(~{{ st.long_minutes }} min)</span></button>
            <button v-if="st && st.running" class="btn sm danger" @click="smartTest('abort')">{{ t('Arrêter le test') }}</button>
          </div>
          <div v-if="st && st.running" class="col" style="gap: 4px"><span class="tiny">{{ t('Test en cours') }} — {{ 100 - (st.remaining_percent || 0) }} %</span><div class="progress"><div :style="{ width: (100 - (st.remaining_percent || 0)) + '%' }"></div></div></div>
          <div v-else-if="st && st.status" class="tiny muted">{{ st.status }}</div>
          <div class="tiny faint">{{ t('Le test rapide vérifie l’électronique et une partie de la surface. Le test approfondi lit tout le disque : il peut durer des heures, le disque reste utilisable pendant ce temps.') }}</div>
          <table v-if="st && st.log && st.log.length" class="table small"><thead><tr><th>{{ t('Type') }}</th><th>{{ t('Résultat') }}</th><th>{{ t('À (heures)') }}</th></tr></thead>
            <tbody><tr v-for="(l, i) in st.log" :key="i"><td>{{ l.type }}</td><td :class="l.passed === false ? 'danger-text' : 'ok-text'">{{ l.status }}</td><td>{{ l.hours }}</td></tr></tbody></table>
        </div>
        <div v-if="smartDlg.data.attributes.length" class="table-wrap" style="max-height: 300px">
          <table class="table small"><thead><tr><th>ID</th><th>{{ t('Attribut') }}</th><th>{{ t('Valeur') }}</th><th>{{ t('Seuil') }}</th><th>{{ t('Brut') }}</th></tr></thead>
            <tbody><tr v-for="a in smartDlg.data.attributes" :key="a.id"><td>{{ a.id }}</td><td>{{ a.name }}</td><td>{{ a.value }}</td><td>{{ a.thresh }}</td><td class="mono">{{ a.raw }}</td></tr></tbody></table>
        </div>
      </template>
    </Modal>
  </div>
</template>

<script setup>
import { computed, onMounted, onUnmounted, ref } from 'vue'
import {
  Layers, HardDrive, PlusCircle, RefreshCw, Plus, Database, Shuffle, Replace, ShieldCheck, Trash2,
  AlertTriangle, Stethoscope, Info, Zap, PieChart, Moon, Gauge, ArrowRight, Microscope,
} from 'lucide-vue-next'
import { api, bytes } from '../api'
import { toast, toastError, pollJobsSoon } from '../store'
import { t } from '../i18n'
import Modal from '../components/Modal.vue'
import CachePanel from './storage/CachePanel.vue'
import QuotaPanel from './storage/QuotaPanel.vue'
import PowerPanel from './storage/PowerPanel.vue'

const tab = ref('pools')
const pools = ref([])
const disks = ref([])
const smart = ref({})
const selected = ref([])
const options = ref([])
const choice = ref(null)
const newName = ref('')
const newFs = ref('ext4')
const busy = ref(false)
const mig = ref(null)
const addDlg = ref(null)
const repl = ref(null)
const smartDlg = ref(null)
const io = ref({})
const bench = ref({})
const benchD = ref({})
const st = computed(() => smartDlg.value?.data?.self_test)
const rawSel = computed(() => disks.value.filter((d) => selected.value.includes(d.path)).reduce((a, d) => a + d.size, 0))
const rate = (n, k) => (io.value[n] ? bytes(io.value[n][k]) + '/s' : '—')
const tempClass = (c) => (c >= 55 ? 'danger-text' : c >= 46 ? 'warn-text' : 'ok-text')
function healthLabel(s) {
  if (s.asleep) return t('En veille')
  if (s.passed === false) return t('ÉCHEC')
  if (s.pending > 0) return t('Secteurs instables')
  if (s.reallocated > 0) return t('À surveiller')
  return s.passed ? t('Bon') : '—'
}
const healthClass = (s) => (s.asleep ? 'info' : s.passed === false || s.pending > 0 ? 'danger' : s.reallocated > 0 ? 'warn' : s.passed ? 'ok' : '')
async function pollIo() {
  if (tab.value !== 'disks') return
  try {
    const s = await api.get('/system/stats')
    const m = {}
    for (const d of s.disks_io || []) m[d.name] = d
    io.value = m
  } catch {}
}
async function benchDisk(d) {
  benchD.value[d.name] = 'run'
  try { benchD.value[d.name] = await api.post(`/storage/disks/${d.name}/bench`) } catch (e) { delete benchD.value[d.name]; toastError(e) }
}
async function benchPool(p) {
  bench.value[p.name] = 'run'
  try { bench.value[p.name] = await api.post(`/storage/pools/${p.name}/bench`) } catch (e) { delete bench.value[p.name]; toastError(e) }
}

const freeDisks = computed(() => disks.value.filter((d) => !d.system && !d.pool))
const pctOf = (p) => (p.size ? Math.round((p.used / p.size) * 100) : 0)
const kindLabel = (p) => p.kind === 'raid' ? `RAID ${p.level}` : p.kind === 'merge' ? t('Fusion (mergerfs)') : p.kind === 'single' ? t('Disque simple') : t('Système')
const raidClass = (r) => (r.failed > 0 || (r.state || '').includes('degraded') ? 'danger' : (r.state || '').match(/resync|recover|reshap/) ? 'warn' : 'ok')
const diskLabel = (path) => { const d = disks.value.find((x) => x.path === path); return d ? `${d.model} · ${bytes(d.size)}` : '' }
function memberState(p, d) {
  if (!p.raid) return t('actif')
  const m = p.raid.members.find((x) => x.device.startsWith(d))
  return m ? m.state : t('absent')
}
function memberClass(p, d) {
  const s = memberState(p, d)
  return s.includes('faulty') || s.includes('absent') ? 'danger' : s.includes('rebuild') || s.includes('spare') ? 'warn' : 'ok'
}
const syncLabel = (a) => ({ resync: t('Synchronisation initiale'), recover: t('Reconstruction'), reshape: t('Remodelage du RAID'), check: t('Vérification'), repair: t('Réparation') })[a] || t('Synchronisation')
function stepLabel(s) {
  switch (s.op) {
    case 'Level1To5': return t('Convertir le miroir RAID 1 en RAID 5 (instantané)')
    case 'Level0To5': return t('Ajouter {d} comme parité : RAID 0 → RAID 5', { d: s.disk })
    case 'Level5To6': return t('Ajouter {d} et passer en RAID 6 sur {n} disques (remodelage)', { d: s.disk, n: s.devices })
    case 'Level6To5': return t('Passer en RAID 5 sur {n} disques (un disque sera libéré)', { n: s.devices })
    case 'Grow': return t('Ajouter {d} et agrandir à {n} disques', { d: s.disks.join(', '), n: s.devices })
    default: return s.op
  }
}

async function load() {
  try {
    const [p, d] = await Promise.all([api.get('/storage/pools'), api.get('/storage/disks')])
    pools.value = p
    disks.value = d
    for (const x of d) {
      if (!smart.value[x.name]) api.get(`/storage/disks/${x.name}/smart`).then((s) => (smart.value[x.name] = s)).catch(() => {})
    }
  } catch (e) { toastError(e) }
}
async function advise() {
  choice.value = null
  if (!selected.value.length) return (options.value = [])
  const r = await api.post('/storage/advisor', { devices: selected.value })
  options.value = r.options
  choice.value = r.options.find((o) => o.recommended) || null
}
async function createPool() {
  busy.value = true
  try {
    await api.post('/storage/pools', { name: newName.value, kind: choice.value.kind, level: choice.value.level, devices: selected.value, fs: newFs.value })
    toast(t('Création du volume lancée'), 'success')
    pollJobsSoon()
    tab.value = 'pools'
    selected.value = []
    choice.value = null
    newName.value = ''
    setTimeout(load, 4000)
  } catch (e) { toastError(e) } finally { busy.value = false }
}
async function removePool(p) {
  if (!confirm(t('Supprimer le volume « {n} » ? TOUTES ses données seront perdues.', { n: p.name }))) return
  if (prompt(t('Tapez le nom du volume pour confirmer')) !== p.name) return
  try { await api.del(`/storage/pools/${p.name}`, { wipe: true }); toast(t('Volume supprimé'), 'success'); load() } catch (e) { toastError(e) }
}
function openMigrate(p) { mig.value = { pool: p, to: '', minAdd: 0, add: [], plan: null, err: '' } }
async function planMig() {
  const m = mig.value
  m.plan = null; m.err = ''
  if (!m.to) return
  try { const r = await api.post(`/storage/pools/${m.pool.name}/plan`, { to: m.to, add: m.add }); m.plan = r.steps; m.ba = r.before ? { before: r.before, after: r.after } : null } catch (e) { m.err = e.message; m.ba = null }
}
async function doMigrate() {
  busy.value = true
  try {
    await api.post(`/storage/pools/${mig.value.pool.name}/migrate`, { to: mig.value.to, add: mig.value.add })
    toast(t('Migration lancée : suivez la progression dans les tâches'), 'success')
    pollJobsSoon()
    mig.value = null
    load()
  } catch (e) { mig.value.err = e.message } finally { busy.value = false }
}
function openAdd(p) { addDlg.value = { pool: p, add: [], spare: false } }
async function doAdd() {
  busy.value = true
  try { await api.post(`/storage/pools/${addDlg.value.pool.name}/add`, { devices: addDlg.value.add, spare: addDlg.value.spare }); toast(t('Disques ajoutés'), 'success'); pollJobsSoon(); addDlg.value = null; load() } catch (e) { toastError(e) } finally { busy.value = false }
}
function openReplace(p) { repl.value = { pool: p, old: '', new: '' } }
async function doReplace() {
  busy.value = true
  try { const r = await api.post(`/storage/pools/${repl.value.pool.name}/replace`, { old: repl.value.old, new: repl.value.new }); toast(r.message, 'success'); repl.value = null; load() } catch (e) { toastError(e) } finally { busy.value = false }
}
async function maint(p, action) {
  try { await api.post(`/storage/pools/${p.name}/maintenance`, { action }); toast(t('Vérification lancée'), 'success'); load() } catch (e) { toastError(e) }
}
async function wipe(d) {
  if (!confirm(t('Effacer complètement {d} ({m}) ?', { d: d.path, m: d.model }))) return
  try { await api.post('/storage/wipe', { device: d.path }); toast(t('Disque effacé'), 'success'); load() } catch (e) { toastError(e) }
}
async function showSmart(d) {
  smartDlg.value = { disk: d, data: null }
  try { smartDlg.value.data = await api.get(`/storage/disks/${d.name}/smart?wake=true`); smart.value[d.name] = smartDlg.value.data } catch (e) { toastError(e) }
}
async function refreshSmart() {
  const d = smartDlg.value.disk
  try { const s = await api.get(`/storage/disks/${d.name}/smart?wake=true`); if (smartDlg.value) smartDlg.value.data = s; smart.value[d.name] = s } catch {}
}
async function smartTest(kind) {
  try {
    await api.post(`/storage/disks/${smartDlg.value.disk.name}/smart`, { kind })
    toast(kind === 'abort' ? t('Test arrêté') : t('Test SMART lancé'), 'success')
    setTimeout(() => smartDlg.value && refreshSmart(), 2500)
  } catch (e) { toastError(e) }
}

let timer, ioTimer, smTimer
const onJob = (e) => { if (['storage', 'raid'].includes(e.detail.kind)) load() }
onMounted(() => {
  load(); timer = setInterval(load, 8000); ioTimer = setInterval(pollIo, 2000)
  smTimer = setInterval(() => { if (smartDlg.value?.data?.self_test?.running) refreshSmart() }, 10000)
  window.addEventListener('nb-job-done', onJob)
})
onUnmounted(() => { clearInterval(timer); clearInterval(ioTimer); clearInterval(smTimer); window.removeEventListener('nb-job-done', onJob) })
</script>

<style scoped>
.pool { display: flex; flex-direction: column; gap: 14px; }
.usage { display: flex; flex-direction: column; gap: 6px; }
.members { display: grid; grid-template-columns: repeat(auto-fill, minmax(300px, 1fr)); gap: 6px; }
.member { display: flex; align-items: center; gap: 8px; padding: 8px 10px; border-radius: 10px; background: var(--panel); border: 1px solid var(--border); }
.disk-pick { display: grid; grid-template-columns: repeat(auto-fill, minmax(260px, 1fr)); gap: 10px; }
.dp { display: flex; align-items: center; gap: 12px; padding: 12px; }
.dp input { accent-color: var(--accent); }
.sel { border-color: var(--accent) !important; background: color-mix(in srgb, var(--accent) 14%, transparent) !important; }
.options { display: grid; grid-template-columns: repeat(auto-fill, minmax(240px, 1fr)); gap: 10px; }
.small-opts { grid-template-columns: repeat(auto-fill, minmax(180px, 1fr)); }
.opt { display: flex; flex-direction: column; gap: 6px; text-align: left; font: inherit; color: inherit; }
.opt.dis { opacity: 0.45; cursor: not-allowed; }
.big-num { font-size: 22px; font-weight: 700; }
.steps { margin: 0; padding-left: 20px; display: flex; flex-direction: column; gap: 4px; }
.caps { display: grid; grid-template-columns: repeat(auto-fill, minmax(190px, 1fr)); gap: 8px; }
.caps > div { display: flex; flex-direction: column; gap: 2px; padding: 8px 10px; border-radius: 10px; background: var(--panel); border: 1px solid var(--border); }
.caps .k { font-size: 11px; color: var(--muted); }
.ba { display: flex; align-items: center; gap: 10px; }
.ba > .card { flex: 1; gap: 3px; }
.spin { animation: spin 1.5s linear infinite; flex: none; }
</style>

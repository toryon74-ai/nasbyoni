<template>
  <div class="app">
    <nav class="app-side">
      <h4 style="padding: 4px 10px">{{ t('Groupes') }}</h4>
      <button class="nav" :class="{ active: grp === null }" @click="grp = null"><Layers :size="16" />{{ t('Tous les NAS') }} <span class="faint tiny">{{ nodes.length }}</span></button>
      <button v-for="g in groups" :key="g" class="nav" :class="{ active: grp === g }" @click="grp = g"><FolderTree :size="16" /><span class="ellipsis">{{ g }}</span> <span class="faint tiny">{{ nodes.filter((n) => n.group === g).length }}</span></button>
      <button v-if="nodes.some((n) => !n.group)" class="nav" :class="{ active: grp === '' }" @click="grp = ''"><Folder :size="16" />{{ t('Sans groupe') }}</button>
      <div class="sep"></div>
      <button class="nav" @click="inviteDlg = true; makeInvite()"><UserPlus :size="16" />{{ t('Inviter un NAS') }}</button>
      <button class="nav" @click="joinDlg = { url: '', code: '' }"><LogIn :size="16" />{{ t('Rejoindre un NAS') }}</button>
    </nav>
    <section class="app-main col" style="gap: 14px">
      <div class="row between wrap">
        <div><h3 style="margin: 0">{{ t('Mes NAS') }}</h3><div class="tiny muted">{{ t('Tous vos NAS nasbyoni dans une seule interface : état, VM, transferts.') }}</div></div>
        <button class="btn sm icon" :disabled="loading" @click="load"><RefreshCw :size="14" :class="{ spin: loading }" /></button>
      </div>

      <!-- totaux du groupe (« pool ») -->
      <div class="row wrap totals">
        <div class="card stat"><span class="tiny muted">{{ t('NAS en ligne') }}</span><b>{{ online.length }} / {{ shown.length }}</b></div>
        <div class="card stat"><span class="tiny muted">{{ t('Cœurs') }}</span><b>{{ sum('cores') }}</b></div>
        <div class="card stat"><span class="tiny muted">{{ t('Mémoire') }}</span><b>{{ bytes(sum('mem_used')) }} / {{ bytes(sum('mem_total')) }}</b></div>
        <div class="card stat"><span class="tiny muted">{{ t('Stockage') }}</span><b>{{ bytes(storage.used) }} / {{ bytes(storage.size) }}</b></div>
        <div class="card stat"><span class="tiny muted">{{ t('VM') }}</span><b>{{ vmCount.on }} / {{ vmCount.all }}</b> <span class="tiny faint">{{ t('allumées') }}</span></div>
      </div>

      <div v-if="!peersCount && !loading" class="card col">
        <b>{{ t('Ajoutez votre premier NAS') }}</b>
        <span class="small muted">{{ t('Sur ce NAS : « Inviter un NAS » donne un code. Sur l’autre NAS : « Rejoindre un NAS », puis l’adresse de celui-ci et le code. Les deux se reconnaissent ensuite avec des jetons secrets.') }}</span>
      </div>

      <div class="nodes">
        <div v-for="n in shown" :key="n.id" class="card col node" :class="{ off: !n.online }">
          <div class="row between">
            <div class="row" style="min-width: 0">
              <Server :size="20" :style="{ color: n.online ? 'var(--ok)' : 'var(--faint)' }" />
              <div style="min-width: 0"><b class="ellipsis">{{ n.name }}</b> <span v-if="n.me" class="badge accent">{{ t('ce NAS') }}</span>
                <div class="tiny faint mono ellipsis">{{ n.me ? t('ici') : n.url }} · {{ n.s?.version || '' }}</div></div>
            </div>
            <div class="row">
              <span v-if="n.group" class="badge">{{ n.group }}</span>
              <button class="btn sm icon ghost" @click="menu = menu === n.id ? null : n.id"><MoreHorizontal :size="15" /></button>
            </div>
            <div v-if="menu === n.id" class="nmenu card" @click.stop>
              <button class="btn sm" @click="setGroup(n)"><FolderTree :size="14" />{{ t('Changer de groupe') }}</button>
              <template v-if="!n.me">
                <a class="btn sm" :href="n.url" target="_blank" rel="noopener"><ExternalLink :size="14" />{{ t('Ouvrir son interface') }}</a>
                <button class="btn sm" @click="rename(n)"><PencilLine :size="14" />{{ t('Renommer') }}</button>
                <button class="btn sm" @click="changeUrl(n)"><Link :size="14" />{{ t('Changer l’adresse') }}</button>
                <button class="btn sm danger" @click="removeNode(n)"><Unlink :size="14" />{{ t('Retirer du groupe') }}</button>
              </template>
            </div>
          </div>
          <div v-if="!n.online" class="small danger-text">{{ t('Injoignable') }} <span class="tiny faint">{{ n.error }}</span></div>
          <template v-else>
            <div class="meters">
              <div><div class="row between tiny"><span>CPU · {{ n.s.cores }} {{ t('cœurs') }}</span><span>{{ Math.round(n.s.cpu) }} %</span></div><div class="progress"><div :style="{ width: n.s.cpu + '%' }"></div></div></div>
              <div><div class="row between tiny"><span>{{ t('Mémoire') }}</span><span>{{ bytes(n.s.mem_used) }} / {{ bytes(n.s.mem_total) }}</span></div><div class="progress"><div :style="{ width: pct(n.s.mem_used, n.s.mem_total) + '%' }"></div></div></div>
              <div v-for="p in poolsOf(n)" :key="p.name"><div class="row between tiny"><span><HardDrive :size="11" /> {{ p.name }}</span><span>{{ bytes(p.used) }} / {{ bytes(p.size) }}</span></div><div class="progress" :class="{ warn: pct(p.used, p.size) > 85 }"><div :style="{ width: pct(p.used, p.size) + '%' }"></div></div></div>
            </div>
            <div class="tiny muted">{{ [t('{a} appli(s)', { a: n.s.apps }), n.s.temp ? Math.round(n.s.temp) + ' °C' : '', t('allumé depuis {d}', { d: duration(n.s.uptime) })].filter(Boolean).join(' · ') }}</div>
            <div class="col vms">
              <div class="tiny muted">{{ t('Machines virtuelles') }}</div>
              <div v-if="!n.s.vms.length" class="tiny faint">{{ t('aucune') }}</div>
              <div v-for="v in n.s.vms" :key="v.name" class="row between vrow">
                <div class="row" style="min-width: 0"><span class="dot" :class="v.state"></span><span class="ellipsis small">{{ v.name }}</span>
                  <span class="tiny faint">{{ v.vcpus ? v.vcpus + ' vCPU · ' : '' }}{{ v.memory_mb ? Math.round(v.memory_mb / 1024 * 10) / 10 + ' Go' : '' }}</span></div>
                <div class="row">
                  <button v-if="v.state !== 'running'" class="btn xs icon" :title="t('Démarrer')" @click="vmAction(n, v, 'start')"><Play :size="13" /></button>
                  <button v-else class="btn xs icon" :title="t('Éteindre')" @click="vmAction(n, v, 'shutdown')"><Square :size="13" /></button>
                  <button v-if="v.managed && targets(n).length" class="btn xs" @click="mig = { from: n, vm: v, target: targets(n)[0].id, remove_source: true, shutdown: v.state === 'running' }"><ArrowRightLeft :size="13" />{{ t('Transférer') }}</button>
                </div>
              </div>
            </div>
          </template>
        </div>
      </div>
    </section>

    <Modal v-if="inviteDlg" :title="t('Inviter un NAS')" width="min(520px,96vw)" @close="inviteDlg = false">
      <div v-if="!invite" class="row"><span class="spinner"></span></div>
      <template v-else>
        <div class="small muted">{{ t('Sur l’autre NAS : Mes NAS › « Rejoindre un NAS », puis saisissez :') }}</div>
        <div class="card col">
          <div class="field"><label>{{ t('Adresse de ce NAS') }}</label><div v-for="a in invite.addresses" :key="a" class="mono">{{ a }}</div></div>
          <div class="field"><label>{{ t('Code (valable 15 minutes, une seule fois)') }}</label><div class="code mono">{{ invite.code }}</div></div>
        </div>
      </template>
    </Modal>

    <Modal v-if="joinDlg" :title="t('Rejoindre un NAS')" width="min(520px,96vw)" @close="joinDlg = null">
      <div class="small muted">{{ t('Sur l’autre NAS, ouvrez Mes NAS › « Inviter un NAS » pour obtenir son adresse et un code.') }}</div>
      <div class="field"><label>{{ t('Adresse de l’autre NAS') }}</label><input class="input mono" v-model.trim="joinDlg.url" placeholder="http://192.168.1.30" /></div>
      <div class="field"><label>{{ t('Code d’invitation') }}</label><input class="input mono" v-model.trim="joinDlg.code" placeholder="ABCD1234EF" /></div>
      <div class="row end"><button class="btn primary" :disabled="!joinDlg.url || !joinDlg.code || busy" @click="join"><span v-if="busy" class="spinner"></span>{{ t('Associer') }}</button></div>
    </Modal>

    <Modal v-if="mig" :title="t('Transférer « {v} »', { v: mig.vm.name })" width="min(520px,96vw)" @close="mig = null">
      <div class="field"><label>{{ t('Vers') }}</label>
        <select class="select" v-model="mig.target"><option v-for="x in targets(mig.from)" :key="x.id" :value="x.id">{{ x.name }}</option></select></div>
      <div class="tabs"><button class="tab" :class="{ active: mig.remove_source }" @click="mig.remove_source = true">{{ t('Déplacer') }}</button><button class="tab" :class="{ active: !mig.remove_source }" @click="mig.remove_source = false">{{ t('Copier') }}</button></div>
      <label v-if="mig.vm.state === 'running'" class="check"><input type="checkbox" v-model="mig.shutdown" />{{ t('Éteindre la VM pour le transfert') }}</label>
      <div class="tiny muted">{{ t('Transfert à froid : la VM est arrêtée, ses disques sont envoyés, puis elle est créée sur l’autre NAS (les périphériques USB/PCI et les ISO absentes sont retirés). Avec « Déplacer », l’original est supprimé une fois le transfert réussi. Une copie reçoit une nouvelle adresse MAC.') }}</div>
      <div class="row end"><button class="btn primary" :disabled="busy" @click="migrate"><ArrowRightLeft :size="15" />{{ mig.remove_source ? t('Déplacer') : t('Copier') }}</button></div>
    </Modal>
  </div>
</template>

<script setup>
import { computed, onMounted, onUnmounted, ref } from 'vue'
import {
  Layers, Folder, FolderTree, UserPlus, LogIn, RefreshCw, Server, MoreHorizontal, ExternalLink, PencilLine, Link, Unlink,
  HardDrive, Play, Square, ArrowRightLeft,
} from 'lucide-vue-next'
import Modal from '../components/Modal.vue'
import { api, bytes, pct, duration } from '../api'
import { toast, toastError, pollJobsSoon } from '../store'
import { t } from '../i18n'

const data = ref(null)
const loading = ref(false)
const busy = ref(false)
const grp = ref(null)
const menu = ref(null)
const inviteDlg = ref(false)
const invite = ref(null)
const joinDlg = ref(null)
const mig = ref(null)

const nodes = computed(() => {
  if (!data.value) return []
  const me = { id: data.value.me.id, me: true, name: data.value.me.name, group: data.value.my_group || '', online: true, s: data.value.me }
  return [me, ...data.value.peers.map((p) => ({ ...p, s: p.status }))]
})
const peersCount = computed(() => (data.value?.peers || []).length)
const groups = computed(() => [...new Set(nodes.value.map((n) => n.group).filter(Boolean))].sort())
const shown = computed(() => nodes.value.filter((n) => grp.value === null || n.group === grp.value))
const online = computed(() => shown.value.filter((n) => n.online))
const sum = (k) => online.value.reduce((a, n) => a + (n.s[k] || 0), 0)
const poolsOf = (n) => (n.s.pools?.length ? n.s.pools : [{ name: 'DATA', ...n.s.data }]).filter((p) => p.size)
const storage = computed(() => online.value.reduce((a, n) => { for (const p of poolsOf(n)) { a.size += p.size || 0; a.used += p.used || 0 } return a }, { size: 0, used: 0 }))
const vmCount = computed(() => {
  const all = online.value.flatMap((n) => n.s.vms || [])
  return { all: all.length, on: all.filter((v) => v.state === 'running').length }
})
const targets = (from) => nodes.value.filter((n) => n.id !== from.id && n.online)

async function load() {
  loading.value = true
  try { data.value = await api.get('/cluster') } catch (e) { toastError(e) } finally { loading.value = false }
}
async function makeInvite() { invite.value = null; try { invite.value = await api.post('/cluster/invite') } catch (e) { toastError(e); inviteDlg.value = false } }
async function join() {
  busy.value = true
  try { const r = await api.post('/cluster/join', joinDlg.value); toast(t('Associé à {n}', { n: r.name }), 'success'); joinDlg.value = null; load() } catch (e) { toastError(e) } finally { busy.value = false }
}
async function patch(n, b) { menu.value = null; try { await api.put('/cluster/peers/' + (n.me ? 'me' : n.id), b); load() } catch (e) { toastError(e) } }
function setGroup(n) { const g = prompt(t('Nom du groupe (vide = sans groupe)'), n.group || ''); if (g !== null) patch(n, { group: g }) }
function rename(n) { const v = prompt(t('Nom affiché'), n.name); if (v) patch(n, { name: v }) }
function changeUrl(n) { const v = prompt(t('Adresse du NAS'), n.url); if (v) patch(n, { url: v }) }
async function removeNode(n) {
  menu.value = null
  if (!confirm(t('Retirer {n} du groupe ? Les deux NAS ne se verront plus.', { n: n.name }))) return
  try { await api.del('/cluster/peers/' + n.id); load() } catch (e) { toastError(e) }
}
async function vmAction(n, v, action) {
  try {
    if (n.me) await api.post(`/vms/${v.name}/action`, { action })
    else await api.post(`/cluster/peers/${n.id}/vms/${v.name}/action`, { action })
    toast(t('Action envoyée'), 'success')
    setTimeout(load, 2500)
  } catch (e) { toastError(e) }
}
async function migrate() {
  const m = mig.value
  busy.value = true
  try {
    const body = { target: m.target, remove_source: m.remove_source, shutdown: m.shutdown }
    if (m.from.me) { await api.post(`/cluster/vms/${m.vm.name}/migrate`, body); pollJobsSoon() }
    else {
      const me = nodes.value.find((x) => x.me)
      const r = await api.post(`/cluster/peers/${m.from.id}/vms/${m.vm.name}/migrate`, { ...body, target: m.target === me.id ? 'me' : m.target })
      toast(t('Transfert lancé sur {n} : suivez-le dans ses tâches', { n: r.on }))
    }
    mig.value = null
    toast(t('Transfert lancé'), 'success')
  } catch (e) { toastError(e) } finally { busy.value = false }
}
let timer
onMounted(() => { load(); timer = setInterval(load, 15000) })
onUnmounted(() => clearInterval(timer))
</script>

<style scoped>
.totals .stat { padding: 10px 14px; min-width: 130px; display: flex; flex-direction: column; gap: 2px; }
.nodes { display: grid; grid-template-columns: repeat(auto-fill, minmax(340px, 1fr)); gap: 12px; }
.node { position: relative; gap: 10px; }
.node.off { opacity: 0.7; }
.nmenu { position: absolute; right: 10px; top: 44px; z-index: 10; display: flex; flex-direction: column; gap: 6px; padding: 10px; background: var(--glass-strong); width: 220px; }
.meters { display: flex; flex-direction: column; gap: 6px; }
.vms { gap: 4px; border-top: 1px solid var(--border); padding-top: 8px; }
.vrow { gap: 6px; }
.dot { width: 8px; height: 8px; border-radius: 50%; background: var(--faint); flex: none; }
.dot.running { background: var(--ok); }
.dot.paused { background: var(--warn); }
.code { font-size: 26px; letter-spacing: 3px; font-weight: 700; }
.btn.xs { padding: 3px 7px; height: auto; font-size: 12px; }
.spin { animation: spin 1s linear infinite; }
@keyframes spin { to { transform: rotate(360deg); } }
</style>

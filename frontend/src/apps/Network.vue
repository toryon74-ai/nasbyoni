<template>
  <div class="app">
  <nav class="app-side">
    <button class="nav" :class="{ active: tab === 'net' }" @click="tab = 'net'"><Network :size="17" />{{ t('Réseau') }}</button>
    <button class="nav" :class="{ active: tab === 'fw' }" @click="tab = 'fw'"><ShieldCheck :size="17" />{{ t('Pare-feu') }}</button>
  </nav>
  <Firewall v-if="tab === 'fw'" />
  <div v-else class="app-main">
    <div class="toolbar"><h2>{{ t('Réseau du NAS') }}</h2><div class="grow"></div>
      <button class="btn sm primary" @click="openNew"><Plus :size="14" />{{ t('Nouvelle connexion') }}</button>
      <button class="btn sm" @click="load"><RefreshCw :size="14" /></button></div>

    <h4>{{ t('Cartes réseau') }} <span class="tiny faint">({{ nics.length }})</span></h4>
    <div class="cards">
      <div v-for="i in nics" :key="i.name" class="card col nic">
        <div class="row between"><div class="row"><EthernetPort :size="18" /><b>{{ i.name }}</b></div>
          <span class="badge" :class="i.state === 'UP' ? 'ok' : 'danger'">{{ i.state === 'UP' ? t('branchée') : t('débranchée') }}</span></div>
        <div class="tiny muted mono">{{ i.mac }}</div>
        <div class="small">{{ i.speed_mbps ? (i.speed_mbps >= 1000 ? i.speed_mbps / 1000 + ' Gb/s' : i.speed_mbps + ' Mb/s') : '—' }}
          <span v-if="i.master" class="badge info">{{ t('membre de {m}', { m: i.master }) }}</span></div>
        <div class="mono tiny">{{ i.addresses.filter((a) => a.family === 'inet').map((a) => a.address + '/' + a.prefix).join(', ') || (i.master ? '' : t('pas d’adresse')) }}</div>
        <div v-if="rate(i.name)" class="tiny faint">↓ {{ bytes(rate(i.name).read) }}/s · ↑ {{ bytes(rate(i.name).write) }}/s</div>
      </div>
    </div>

    <h4>{{ t('Connexions') }}</h4>
    <div class="cards">
      <div v-for="c in data.connections" :key="c.uuid" class="card col">
        <div class="row between"><b>{{ c.name }}</b><span class="badge" :class="c.state === 'activated' ? 'ok' : ''">{{ c.state || t('inactive') }}</span></div>
        <div class="tiny muted">{{ c.type }} · {{ c.device || '—' }}</div>
        <div class="small">{{ t('Mode') }} : <b>{{ c.method === 'manual' ? t('IP fixe') : c.method === 'auto' ? t('Automatique (DHCP)') : c.method }}</b></div>
        <div v-if="c.addresses" class="mono small">{{ c.addresses }}</div>
        <div v-if="c.gateway" class="tiny muted">{{ t('Passerelle') }} {{ c.gateway }} · DNS {{ c.dns || '—' }}</div>
        <div class="row wrap" v-if="!c.type.includes('slave') && !c.type.includes('loopback')">
          <div class="grow"></div>
          <button class="btn sm" :title="c.state === 'activated' ? t('Désactiver') : t('Activer')" @click="toggle(c)"><Power :size="14" /></button>
          <button v-if="c.device !== 'br0' && c.name !== 'br0'" class="btn sm danger" @click="removeCon(c)"><Trash2 :size="14" /></button>
          <button class="btn sm" @click="edit(c)"><Pencil :size="14" />{{ t('Modifier l’IP') }}</button></div>
      </div>
    </div>

    <h4>{{ t('Interfaces') }}</h4>
    <div class="table-wrap"><table class="table small">
      <thead><tr><th>{{ t('Nom') }}</th><th>{{ t('État') }}</th><th>MAC</th><th>{{ t('Adresses') }}</th><th>{{ t('Vitesse') }}</th></tr></thead>
      <tbody><tr v-for="i in data.interfaces.filter((x) => showVirtual || !x.virtual)" :key="i.name">
        <td><b>{{ i.name }}</b><span v-if="i.master" class="tiny faint"> → {{ i.master }}</span></td>
        <td><span class="badge" :class="i.state === 'UP' ? 'ok' : ''">{{ i.state }}</span></td>
        <td class="mono tiny">{{ i.mac }}</td>
        <td class="mono tiny">{{ i.addresses.map((a) => a.address + '/' + a.prefix).join(', ') || '—' }}</td>
        <td>{{ i.speed_mbps ? i.speed_mbps + ' Mb/s' : '—' }}</td>
      </tr></tbody></table></div>
    <label class="check small"><input type="checkbox" v-model="showVirtual" />{{ t('Afficher les interfaces virtuelles (Docker, VM)') }}</label>

    <h4>{{ t('Test de connexion') }}</h4>
    <div class="row"><input class="input" v-model.trim="host" placeholder="1.1.1.1" style="max-width: 280px" /><button class="btn" @click="ping"><Activity :size="14" />Ping</button></div>
    <pre v-if="pingOut" class="log">{{ pingOut }}</pre>
    <div class="small muted">DNS : <span class="mono">{{ data.dns.join(', ') }}</span></div>

    <Modal v-if="nw" :title="t('Nouvelle connexion')" width="min(620px,96vw)" @close="nw = null">
      <div class="options">
        <button v-for="k in kinds" :key="k.id" class="card hover opt" :class="{ sel: nw.kind === k.id }" @click="nw.kind = k.id; nw.ifname = k.def">
          <b>{{ t(k.label) }}</b><span class="tiny muted">{{ t(k.note) }}</span></button>
      </div>
      <div class="form cols-2">
        <div v-if="nw.kind !== 'ethernet'" class="field"><label>{{ t('Nom de l’interface') }}</label><input class="input mono" v-model.trim="nw.ifname" /></div>
        <div v-if="nw.kind === 'ethernet'" class="field span-2"><label>{{ t('Carte') }}</label>
          <select class="select" v-model="nw.ifname"><option v-for="i in nics" :key="i.name" :value="i.name">{{ i.name }} · {{ i.mac }}{{ i.master ? ' (' + i.master + ')' : '' }}</option></select></div>
        <div v-if="nw.kind === 'bond'" class="field"><label>{{ t('Mode d’agrégat') }}</label>
          <select class="select" v-model="nw.bond_mode">
            <option value="balance-alb">{{ t('Équilibrage adaptatif (aucun réglage du switch)') }}</option>
            <option value="802.3ad">{{ t('LACP 802.3ad (switch compatible requis)') }}</option>
            <option value="active-backup">{{ t('Secours (une carte active à la fois)') }}</option>
            <option value="balance-rr">{{ t('Tourniquet (round-robin)') }}</option>
          </select></div>
        <div v-if="nw.kind === 'vlan'" class="field"><label>{{ t('Carte parente') }}</label>
          <select class="select" v-model="nw.parent"><option v-for="i in [...nics, ...bridges]" :key="i.name" :value="i.name">{{ i.name }}</option></select></div>
        <div v-if="nw.kind === 'vlan'" class="field"><label>{{ t('Numéro de VLAN') }}</label><input class="input" type="number" min="1" max="4094" v-model.number="nw.vlan_id" @input="nw.ifname = (nw.parent || 'eth0') + '.' + nw.vlan_id" /></div>
        <div v-if="nw.kind === 'bond' || nw.kind === 'bridge'" class="field span-2"><label>{{ t('Cartes membres') }}</label>
          <label v-for="i in nics" :key="i.name" class="check"><input type="checkbox" :value="i.name" v-model="nw.ports" />{{ i.name }} <span class="mono tiny muted">{{ i.mac }} · {{ i.speed_mbps ? i.speed_mbps + ' Mb/s' : '' }} {{ i.master ? '· ' + t('actuellement dans {m}', { m: i.master }) : '' }}</span></label></div>
        <div class="field"><label>{{ t('Adresse IP') }}</label><select class="select" v-model="nw.method"><option value="auto">{{ t('Automatique (DHCP)') }}</option><option value="manual">{{ t('IP fixe') }}</option><option value="disabled">{{ t('Aucune (réservée aux VM)') }}</option></select></div>
        <div class="field"><label>MTU</label><select class="select" v-model="nw.mtu"><option :value="null">{{ t('par défaut (1500)') }}</option><option :value="9000">9000 (jumbo frames)</option></select></div>
        <template v-if="nw.method === 'manual'">
          <div class="field"><label>{{ t('Adresse / préfixe') }}</label><input class="input mono" v-model.trim="nw.address" placeholder="192.168.1.21/24" /></div>
          <div class="field"><label>{{ t('Passerelle') }}</label><input class="input mono" v-model.trim="nw.gateway" placeholder="192.168.1.1" /></div>
          <div class="field span-2"><label>DNS</label><input class="input mono" v-model.trim="nw.dns" placeholder="1.1.1.1" /></div>
        </template>
      </div>
      <div v-if="nw.kind === 'bridge'" class="notice info small"><Info :size="16" />{{ t('Un pont dédié permet de brancher des VM sur une carte réseau précise (ex. une 2ᵉ carte pour un routeur virtuel). Il apparaîtra dans l’éditeur de VM.') }}</div>
      <div class="notice warn small"><AlertTriangle :size="16" />{{ t('Les cartes choisies quittent leur configuration actuelle. Si vous utilisez l’une d’elles pour cette page, la connexion peut être coupée quelques secondes.') }}</div>
      <template #footer><button class="btn" @click="nw = null">{{ t('Annuler') }}</button><button class="btn primary" @click="createCon">{{ t('Créer') }}</button></template>
    </Modal>

    <Modal v-if="dlg" :title="t('Adresse IP de {n}', { n: dlg.c.name })" @close="dlg = null">
      <div class="field"><label>{{ t('Mode') }}</label><select class="select" v-model="dlg.method"><option value="auto">{{ t('Automatique (DHCP)') }}</option><option value="manual">{{ t('IP fixe') }}</option></select></div>
      <div v-if="dlg.method === 'manual'" class="form cols-2">
        <div class="field span-2"><label>{{ t('Adresse / préfixe') }}</label><input class="input mono" v-model.trim="dlg.address" placeholder="192.168.1.20/24" /></div>
        <div class="field"><label>{{ t('Passerelle') }}</label><input class="input mono" v-model.trim="dlg.gateway" placeholder="192.168.1.1" /></div>
        <div class="field"><label>DNS</label><input class="input mono" v-model.trim="dlg.dns" placeholder="1.1.1.1, 9.9.9.9" /></div>
      </div>
      <div class="notice warn small"><AlertTriangle :size="16" />{{ t('Une erreur peut rendre le NAS injoignable. En cas de problème, sur l’écran du NAS, choisissez « Réinitialiser le réseau (DHCP) ».') }}</div>
      <template #footer><button class="btn" @click="dlg = null">{{ t('Annuler') }}</button><button class="btn primary" @click="save">{{ t('Appliquer') }}</button></template>
    </Modal>
  </div>
  </div>

</template>

<script setup>
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { RefreshCw, Pencil, Activity, AlertTriangle, Network, ShieldCheck, Plus, Power, Trash2, EthernetPort, Info } from 'lucide-vue-next'
import Firewall from './Firewall.vue'
import { api, bytes } from '../api'
import { toast, toastError } from '../store'
import { t } from '../i18n'
import Modal from '../components/Modal.vue'

const props = defineProps({ section: String })
const tab = ref(props.section === 'firewall' ? 'fw' : 'net')
const data = ref({ interfaces: [], connections: [], dns: [] })
const showVirtual = ref(false)
const host = ref('1.1.1.1')
const pingOut = ref('')
const dlg = ref(null)
async function load() { try { data.value = await api.get('/network') } catch (e) { toastError(e) } }
const nics = computed(() => data.value.interfaces.filter((i) => !i.virtual && !/^(br|bond|wg|tun)/.test(i.name) && !i.name.includes('.')))
const bridges = computed(() => data.value.interfaces.filter((i) => /^br\d/.test(i.name)))
const io = ref({})
const rate = (n) => io.value[n]
const kinds = [
  { id: 'bond', def: 'bond0', label: 'Agrégat de liens', note: 'Plusieurs cartes = plus de débit et une connexion de secours.' },
  { id: 'bridge', def: 'br1', label: 'Pont pour VM', note: 'Brancher des VM directement sur une carte.' },
  { id: 'vlan', def: 'eth0.10', label: 'VLAN', note: 'Réseau virtuel séparé sur la même carte.' },
  { id: 'ethernet', def: '', label: 'Carte seule', note: 'Une carte avec sa propre adresse IP.' },
]
const nw = ref(null)
function openNew() { nw.value = { kind: 'bond', ifname: 'bond0', ports: [], bond_mode: 'balance-alb', parent: nics.value[0]?.name || '', vlan_id: 10, method: 'auto', address: '', gateway: '', dns: '', mtu: null } }
async function createCon() {
  try { const r = await api.post('/network/connections', nw.value); toast(r.message, 'success', 9000); nw.value = null; setTimeout(load, 5000) } catch (e) { toastError(e) }
}
async function toggle(c) {
  const up = c.state !== 'activated'
  if (!up && !confirm(t('Désactiver « {n} » ? Si vous êtes connecté par cette carte, la page sera coupée.', { n: c.name }))) return
  try { await api.post(`/network/connections/${c.uuid}/state`, { up }); setTimeout(load, 3000) } catch (e) { toastError(e) }
}
async function removeCon(c) {
  if (!confirm(t('Supprimer la connexion « {n} » ? Les cartes membres repasseront en DHCP.', { n: c.name }))) return
  try { await api.del(`/network/connections/${c.uuid}`); toast(t('Connexion supprimée'), 'success'); setTimeout(load, 3000) } catch (e) { toastError(e) }
}
let ioT
onMounted(() => { ioT = setInterval(async () => { try { const s = await api.get('/system/stats'); const m = {}; for (const x of s.ifaces || []) m[x.name] = x; io.value = m } catch {} }, 2000) })
onUnmounted(() => clearInterval(ioT))
function edit(c) { dlg.value = { c, method: c.method === 'manual' ? 'manual' : 'auto', address: (c.addresses || '').split(',')[0].trim(), gateway: c.gateway, dns: (c.dns || '').replaceAll(',', ', ') } }
async function save() {
  try {
    const r = await api.put('/network/connections/' + dlg.value.c.uuid, dlg.value)
    toast(r.message, 'success', 9000)
    const newIp = dlg.value.method === 'manual' ? dlg.value.address.split('/')[0] : null
    dlg.value = null
    if (newIp && newIp !== location.hostname) setTimeout(() => (location.href = `${location.protocol}//${newIp}${location.port ? ':' + location.port : ''}/`), 6000)
    else setTimeout(load, 5000)
  } catch (e) { toastError(e) }
}
async function ping() { pingOut.value = '…'; try { pingOut.value = (await api.post('/network/ping', { host: host.value })).text } catch (e) { pingOut.value = e.message } }
onMounted(load)
</script>

<style scoped>
.options { display: grid; grid-template-columns: repeat(auto-fill, minmax(130px, 1fr)); gap: 8px; }
.opt { display: flex; flex-direction: column; gap: 4px; text-align: left; font: inherit; color: inherit; }
.sel { border-color: var(--accent) !important; background: color-mix(in srgb, var(--accent) 14%, transparent) !important; }
.app-main { height: 100%; }
.app { height: 100%; }
</style>

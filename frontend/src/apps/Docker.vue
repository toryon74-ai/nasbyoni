<template>
  <div class="app">
    <nav class="app-side">
      <button v-for="s in tabs" :key="s.id" class="nav" :class="{ active: tab === s.id }" @click="go(s.id)"><component :is="s.icon" :size="17" />{{ t(s.label) }}</button>
    </nav>
    <section class="app-main">
      <!-- APPS -->
      <template v-if="tab === 'apps'">
        <div class="toolbar"><h2>{{ t('Applications installées') }}</h2><div class="grow"></div><button class="btn sm" @click="load"><RefreshCw :size="14" /></button></div>
        <div class="notice info small"><ShieldCheck :size="16" />{{ t('« Ouvrir » affiche l’application dans le NAS via la passerelle sécurisée : pas de port à ouvrir sur la box, pas de Nginx Proxy Manager. Sans connexion au NAS, l’accès est refusé (401).') }}</div>
        <div v-if="!apps.length" class="empty"><Package :size="44" />{{ t('Aucune application. Installez-en depuis la Boutique ou en personnalisé.') }}</div>
        <div class="table-wrap" v-else>
          <table class="table">
            <thead><tr><th>{{ t('Application') }}</th><th>{{ t('État') }}</th><th>{{ t('Port') }}</th><th>{{ t('Accès') }}</th><th></th></tr></thead>
            <tbody>
              <tr v-for="a in apps" :key="a.id">
                <td><div class="row"><div class="app-icon sm" style="background:#ffffff14"><img v-if="a.icon" :src="a.icon" alt="" /></div><div><b>{{ a.title }}</b><div class="tiny muted mono">{{ a.id }}</div></div></div></td>
                <td><span class="badge" :class="a.status === 'running' ? 'ok' : a.status === 'partial' ? 'warn' : 'danger'">{{ stLabel(a.status) }}</span></td>
                <td class="mono">{{ a.port || '—' }}</td>
                <td><select class="select acc" :value="a.access" :title="t('Qui peut ouvrir cette app via le NAS')" @change="(e) => setAccess(a, e.target.value)">
                  <option value="users">{{ t('Tous les comptes') }}</option><option value="admin">{{ t('Admins seulement') }}</option></select></td>
                <td class="actions">
                  <button class="btn sm primary" :title="t('Ouvrir dans le NAS (sans port à ouvrir)')" @click="openContainerApp(a.id, a.title, a.icon, a.index_path || '/')"><AppWindow :size="14" />{{ t('Ouvrir') }}</button>
                  <button class="btn sm icon" :title="t('Ouvrir dans un nouvel onglet')" @click="openWeb(a)"><ExternalLink :size="14" /></button>
                  <button v-if="a.status !== 'running'" class="btn sm icon" :title="t('Démarrer')" @click="appAct(a, 'start')"><Play :size="14" /></button>
                  <button v-else class="btn sm icon" :title="t('Arrêter')" @click="appAct(a, 'stop')"><Square :size="13" /></button>
                  <button class="btn sm icon" :title="t('Redémarrer')" @click="appAct(a, 'restart')"><RotateCcw :size="14" /></button>
                  <button class="btn sm icon" :title="t('Mettre à jour')" @click="appAct(a, 'update')"><Download :size="14" /></button>
                  <button class="btn sm" @click="editCompose(a)"><FileCode2 :size="14" />compose</button>
                  <button class="btn sm danger icon" :title="t('Désinstaller')" @click="uninstall(a)"><Trash2 :size="14" /></button>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </template>

      <!-- CONTENEURS -->
      <template v-if="tab === 'containers'">
        <div class="toolbar"><h2>{{ t('Conteneurs') }}</h2><input class="input" style="max-width: 260px" v-model="filter" :placeholder="t('Filtrer…')" /><div class="grow"></div><button class="btn sm" @click="load"><RefreshCw :size="14" /></button></div>
        <div class="table-wrap">
          <table class="table small">
            <thead><tr><th>{{ t('Nom') }}</th><th>Image</th><th>{{ t('État') }}</th><th>Ports</th><th>CPU</th><th>RAM</th><th></th></tr></thead>
            <tbody>
              <tr v-for="c in filtered" :key="c.ID">
                <td><b>{{ c.Names }}</b><div class="tiny faint mono">{{ c.ID.slice(0, 12) }}</div></td>
                <td class="mono tiny">{{ c.Image }}</td>
                <td><span class="badge" :class="c.State === 'running' ? 'ok' : c.State === 'paused' ? 'warn' : 'danger'">{{ c.State }}</span><div class="tiny faint">{{ c.Status }}</div></td>
                <td class="mono tiny ports">{{ c.Ports || '—' }}</td>
                <td>{{ stat(c, 'CPUPerc') }}</td>
                <td class="tiny">{{ stat(c, 'MemUsage') }}</td>
                <td class="actions">
                  <button v-if="c.State === 'running'" class="btn sm icon" :title="t('Ouvrir dans le NAS (sans port à ouvrir)')" @click="openContainerApp(c.Names, c.Names, '/')"><AppWindow :size="14" /></button>
                  <button v-if="c.State !== 'running'" class="btn sm icon" @click="cAct(c, 'start')"><Play :size="14" /></button>
                  <button v-else class="btn sm icon" @click="cAct(c, 'stop')"><Square :size="13" /></button>
                  <button class="btn sm icon" @click="cAct(c, 'restart')"><RotateCcw :size="14" /></button>
                  <button class="btn sm icon" :title="t('Journaux')" @click="showLogs(c)"><ScrollText :size="14" /></button>
                  <button class="btn sm icon" :title="t('Détails')" @click="inspect(c)"><Info :size="14" /></button>
                  <button class="btn sm danger icon" @click="cAct(c, 'remove')"><Trash2 :size="14" /></button>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </template>

      <!-- IMAGES -->
      <template v-if="tab === 'images'">
        <div class="toolbar"><h2>{{ t('Images') }}</h2><div class="grow"></div>
          <input class="input" style="max-width: 280px" v-model.trim="pullName" placeholder="nginx:latest" /><button class="btn primary sm" :disabled="!pullName" @click="pull"><Download :size="14" />{{ t('Télécharger') }}</button>
          <button class="btn sm" @click="prune"><Eraser :size="14" />{{ t('Nettoyer') }}</button></div>
        <div class="table-wrap"><table class="table small">
          <thead><tr><th>{{ t('Dépôt') }}</th><th>Tag</th><th>ID</th><th>{{ t('Taille') }}</th><th>{{ t('Créée') }}</th><th></th></tr></thead>
          <tbody><tr v-for="i in images" :key="i.ID + i.Tag"><td class="mono">{{ i.Repository }}</td><td>{{ i.Tag }}</td><td class="mono tiny">{{ i.ID.replace('sha256:', '').slice(0, 12) }}</td><td>{{ i.Size }}</td><td class="tiny muted">{{ i.CreatedSince }}</td>
            <td class="actions"><button class="btn sm danger icon" @click="rmi(i)"><Trash2 :size="14" /></button></td></tr></tbody></table></div>
      </template>

      <!-- VOLUMES -->
      <template v-if="tab === 'volumes'">
        <div class="toolbar"><h2>{{ t('Volumes') }}</h2></div>
        <div class="table-wrap"><table class="table small">
          <thead><tr><th>{{ t('Nom') }}</th><th>Driver</th><th></th></tr></thead>
          <tbody><tr v-for="v in volumes" :key="v.Name"><td class="mono">{{ v.Name }}</td><td>{{ v.Driver }}</td><td class="actions"><button class="btn sm danger icon" @click="rmVol(v)"><Trash2 :size="14" /></button></td></tr></tbody></table></div>
      </template>

      <!-- RÉSEAUX -->
      <template v-if="tab === 'networks'">
        <div class="toolbar"><h2>{{ t('Réseaux Docker') }}</h2><div class="grow"></div>
          <input class="input" style="max-width: 180px" v-model.trim="net.name" :placeholder="t('nom')" />
          <select class="select" style="max-width: 150px" v-model="net.driver"><option value="bridge">bridge</option><option value="macvlan">macvlan ({{ t('IP du réseau local') }})</option><option value="ipvlan">ipvlan</option></select>
          <input class="input mono" style="max-width: 170px" v-model.trim="net.subnet" placeholder="192.168.1.0/24" />
          <button class="btn primary sm" :disabled="!net.name" @click="createNet"><Plus :size="14" />{{ t('Créer') }}</button></div>
        <div class="table-wrap"><table class="table small">
          <thead><tr><th>{{ t('Nom') }}</th><th>Driver</th><th>Scope</th><th></th></tr></thead>
          <tbody><tr v-for="n in networks" :key="n.ID"><td class="mono">{{ n.Name }}</td><td>{{ n.Driver }}</td><td>{{ n.Scope }}</td>
            <td class="actions"><button v-if="!['bridge', 'host', 'none'].includes(n.Name)" class="btn sm danger icon" @click="rmNet(n)"><Trash2 :size="14" /></button></td></tr></tbody></table></div>
      </template>

      <!-- INSTALLATION PERSONNALISÉE -->
      <template v-if="tab === 'custom'">
        <h2>{{ t('Installation personnalisée') }}</h2>
        <div class="tabs"><button class="tab" :class="{ active: mode === 'form' }" @click="mode = 'form'">{{ t('Formulaire') }}</button><button class="tab" :class="{ active: mode === 'compose' }" @click="mode = 'compose'">docker-compose</button></div>
        <div class="card form cols-2">
          <div class="field"><label>{{ t('Identifiant (minuscules)') }}</label><input class="input" v-model.trim="custom.id" placeholder="mon-app" /></div>
          <div class="field"><label>{{ t('Nom affiché') }}</label><input class="input" v-model.trim="custom.title" /></div>
          <div class="field"><label>{{ t('Icône (URL)') }}</label><input class="input" v-model.trim="custom.icon" placeholder="https://…/icon.png" /></div>
          <div class="field"><label>{{ t('Port de l’interface web') }}</label><input class="input" v-model.trim="custom.webui_port" placeholder="8080" /></div>
          <template v-if="mode === 'form'">
            <div class="field span-2"><label>{{ t('Image Docker') }}</label><input class="input mono" v-model.trim="custom.image" placeholder="lscr.io/linuxserver/jellyfin:latest" /></div>
            <div class="field span-2"><label>{{ t('Ports (hôte → conteneur)') }}</label>
              <div v-for="(p, i) in custom.ports" :key="i" class="row"><input class="input mono" v-model.trim="p.host" placeholder="8096" /><ArrowRight :size="14" /><input class="input mono" v-model.trim="p.container" placeholder="8096" />
                <select class="select" style="width: 100px" v-model="p.protocol"><option value="tcp">TCP</option><option value="udp">UDP</option></select><button class="btn sm icon" @click="custom.ports.splice(i, 1)"><X :size="13" /></button></div>
              <button class="btn sm" style="width: fit-content" @click="custom.ports.push({ host: '', container: '', protocol: 'tcp' })"><Plus :size="13" />{{ t('Port') }}</button></div>
            <div class="field span-2"><label>{{ t('Volumes (dossier du NAS → conteneur)') }}</label>
              <div v-for="(v, i) in custom.volumes" :key="i" class="row"><input class="input mono" v-model.trim="v.host" placeholder="/DATA/AppData/mon-app/config" /><ArrowRight :size="14" /><input class="input mono" v-model.trim="v.container" placeholder="/config" /><button class="btn sm icon" @click="custom.volumes.splice(i, 1)"><X :size="13" /></button></div>
              <button class="btn sm" style="width: fit-content" @click="custom.volumes.push({ host: '/DATA/AppData/' + (custom.id || 'app') + '/', container: '' })"><Plus :size="13" />{{ t('Volume') }}</button></div>
            <div class="field span-2"><label>{{ t('Variables d’environnement') }}</label>
              <div v-for="(e, i) in custom.env" :key="i" class="row"><input class="input mono" v-model.trim="e.key" placeholder="TZ" />=<input class="input mono" v-model="e.value" placeholder="Europe/Paris" /><button class="btn sm icon" @click="custom.env.splice(i, 1)"><X :size="13" /></button></div>
              <button class="btn sm" style="width: fit-content" @click="custom.env.push({ key: '', value: '' })"><Plus :size="13" />{{ t('Variable') }}</button></div>
            <div class="field"><label>{{ t('Réseau') }}</label><select class="select" v-model="custom.network"><option value="">bridge ({{ t('défaut') }})</option><option value="host">host</option><option v-for="n in networks.filter((x) => !['bridge', 'host', 'none'].includes(x.Name))" :key="n.ID" :value="n.Name">{{ n.Name }}</option></select></div>
            <div class="field"><label>{{ t('Redémarrage') }}</label><select class="select" v-model="custom.restart"><option value="unless-stopped">unless-stopped</option><option value="always">always</option><option value="on-failure">on-failure</option><option value="no">no</option></select></div>
            <label class="check"><input type="checkbox" v-model="custom.privileged" />{{ t('Mode privilégié') }}</label>
          </template>
          <div v-else class="field span-2"><label>docker-compose.yml</label><textarea class="input" rows="18" v-model="custom.compose" spellcheck="false" :placeholder="composeExample"></textarea></div>
          <div class="span-2 row"><div class="grow"></div><button class="btn primary" :disabled="!custom.id || busy" @click="installCustom"><Rocket :size="15" />{{ t('Installer') }}</button></div>
        </div>
      </template>
    </section>

    <Modal v-if="logs" :title="t('Journaux — {n}', { n: logs.name })" width="min(980px,96vw)" @close="logs = null">
      <div class="row"><button class="btn sm" @click="showLogs(logs.c)"><RefreshCw :size="14" />{{ t('Actualiser') }}</button></div>
      <pre class="log" style="max-height: 60vh">{{ logs.text }}</pre>
    </Modal>
    <Modal v-if="insp" :title="insp.Name" width="min(900px,96vw)" @close="insp = null">
      <pre class="log" style="max-height: 65vh">{{ JSON.stringify(insp, null, 2) }}</pre>
    </Modal>
    <Modal v-if="compose" :title="t('Configuration de {n}', { n: compose.app.title })" width="min(900px,96vw)" @close="compose = null">
      <textarea class="input" rows="24" v-model="compose.text" spellcheck="false"></textarea>
      <template #footer><button class="btn" @click="compose = null">{{ t('Annuler') }}</button><button class="btn primary" :disabled="busy" @click="saveCompose">{{ t('Enregistrer et redéployer') }}</button></template>
    </Modal>
  </div>
</template>

<script setup>
import { computed, onMounted, onUnmounted, reactive, ref } from 'vue'
import {
  LayoutGrid, Boxes, Layers, HardDrive, Network, Wrench, RefreshCw, Package, ExternalLink, Play, Square, RotateCcw,
  Download, FileCode2, Trash2, ScrollText, Info, Eraser, Plus, ArrowRight, X, Rocket, AppWindow, ShieldCheck,
} from 'lucide-vue-next'
import { api, appUrl } from '../api'
import { toast, toastError, pollJobsSoon, openContainerApp } from '../store'
import { t } from '../i18n'
import Modal from '../components/Modal.vue'

const props = defineProps({ app: String })
const tabs = [
  { id: 'apps', label: 'Applications', icon: LayoutGrid },
  { id: 'containers', label: 'Conteneurs', icon: Boxes },
  { id: 'images', label: 'Images', icon: Layers },
  { id: 'volumes', label: 'Volumes', icon: HardDrive },
  { id: 'networks', label: 'Réseaux', icon: Network },
  { id: 'custom', label: 'Installation perso', icon: Wrench },
]
const tab = ref('apps')
const apps = ref([])
const containers = ref([])
const stats = ref([])
const images = ref([])
const volumes = ref([])
const networks = ref([])
const filter = ref('')
const pullName = ref('')
const logs = ref(null)
const insp = ref(null)
const compose = ref(null)
const busy = ref(false)
const mode = ref('form')
const net = reactive({ name: '', driver: 'bridge', subnet: '' })
const custom = reactive({ id: '', title: '', icon: '', webui_port: '', image: '', ports: [{ host: '', container: '', protocol: 'tcp' }], volumes: [], env: [{ key: 'TZ', value: 'Europe/Paris' }], network: '', restart: 'unless-stopped', privileged: false, compose: '' })
const composeExample = `services:\n  web:\n    image: nginx:alpine\n    ports:\n      - "8080:80"\n    volumes:\n      - /DATA/AppData/mon-app/html:/usr/share/nginx/html\n    restart: unless-stopped`

const filtered = computed(() => containers.value.filter((c) => !filter.value || (c.Names + c.Image).toLowerCase().includes(filter.value.toLowerCase())))
const stat = (c, k) => stats.value.find((s) => s.Name === c.Names || c.ID.startsWith(s.ID))?.[k] || '—'
const stLabel = (s) => ({ running: t('en marche'), stopped: t('arrêtée'), partial: t('partielle'), unknown: '?' })[s] || s

async function load() {
  try {
    if (tab.value === 'apps') apps.value = await api.get('/apps')
    if (tab.value === 'containers') {
      containers.value = await api.get('/docker/containers')
      api.get('/docker/stats').then((s) => (stats.value = s)).catch(() => {})
    }
    if (tab.value === 'images') images.value = await api.get('/docker/images')
    if (tab.value === 'volumes') volumes.value = await api.get('/docker/volumes')
    if (tab.value === 'networks' || tab.value === 'custom') networks.value = await api.get('/docker/networks')
  } catch (e) { toastError(e) }
}
function go(id) { tab.value = id; load() }
function openWeb(a) { window.open(appUrl(a.id, a.index_path || '/'), '_blank', 'noopener') }
async function appAct(a, action) {
  try { await api.post(`/apps/${a.id}/action`, { action }); toast(t('Action envoyée'), 'success'); pollJobsSoon(); setTimeout(load, 1500); window.dispatchEvent(new Event('nb-apps-changed')) } catch (e) { toastError(e) }
}
async function uninstall(a) {
  if (!confirm(t('Désinstaller {n} ?', { n: a.title }))) return
  const purge = confirm(t('Supprimer aussi ses données (/DATA/AppData/{id}) ? Annuler = les garder.', { id: a.id }))
  appAct(a, purge ? 'uninstall_purge' : 'uninstall')
}
async function setAccess(a, access) {
  try { await api.put(`/apps/${a.id}/access`, { access }); a.access = access; toast(t('Accès mis à jour'), 'success') } catch (e) { toastError(e) }
}
async function editCompose(a) {
  try { const r = await api.get(`/apps/${a.id}/compose`); compose.value = { app: a, text: r.compose } } catch (e) { toastError(e) }
}
async function saveCompose() {
  busy.value = true
  try { await api.put(`/apps/${compose.value.app.id}/compose`, { compose: compose.value.text }); toast(t('Application redéployée'), 'success'); compose.value = null; load() } catch (e) { toastError(e) } finally { busy.value = false }
}
async function cAct(c, action) {
  if (action === 'remove' && !confirm(t('Supprimer le conteneur {n} ?', { n: c.Names }))) return
  try { await api.post(`/docker/containers/${c.ID}/action`, { action }); setTimeout(load, 600) } catch (e) { toastError(e) }
}
async function showLogs(c) { try { const r = await api.get(`/docker/containers/${c.ID}/logs?tail=800`); logs.value = { c, name: c.Names, text: r.text } } catch (e) { toastError(e) } }
async function inspect(c) { try { insp.value = await api.get(`/docker/containers/${c.ID}`) } catch (e) { toastError(e) } }
async function pull() { try { await api.post('/docker/images', { image: pullName.value }); toast(t('Téléchargement lancé'), 'success'); pollJobsSoon(); pullName.value = '' } catch (e) { toastError(e) } }
async function rmi(i) { if (confirm(t('Supprimer l’image {n} ?', { n: i.Repository + ':' + i.Tag }))) try { await api.del('/docker/images/' + i.ID.replace('sha256:', '')); load() } catch (e) { toastError(e) } }
async function prune() { if (confirm(t('Supprimer les conteneurs arrêtés, réseaux et images inutilisés ?'))) try { const r = await api.post('/docker/prune'); toast(r.text.split('\n').pop() || t('Nettoyé'), 'success'); load() } catch (e) { toastError(e) } }
async function rmVol(v) { if (confirm(t('Supprimer le volume {n} ?', { n: v.Name }))) try { await api.del('/docker/volumes/' + v.Name); load() } catch (e) { toastError(e) } }
async function createNet() { try { await api.post('/docker/networks', net); net.name = ''; load() } catch (e) { toastError(e) } }
async function rmNet(n) { if (confirm(t('Supprimer le réseau {n} ?', { n: n.Name }))) try { await api.del('/docker/networks/' + n.ID); load() } catch (e) { toastError(e) } }
async function installCustom() {
  busy.value = true
  try {
    const body = { ...custom, compose: mode.value === 'compose' ? custom.compose : null, ports: custom.ports.filter((p) => p.host && p.container), volumes: custom.volumes.filter((v) => v.host && v.container), env: custom.env.filter((e) => e.key) }
    await api.post('/apps/custom', body)
    toast(t('Installation lancée'), 'success')
    pollJobsSoon()
    tab.value = 'apps'
    setTimeout(load, 2000)
  } catch (e) { toastError(e) } finally { busy.value = false }
}

let timer
onMounted(async () => {
  await load()
  if (props.app) {
    const a = apps.value.find((x) => x.id === props.app)
    if (a) editCompose(a)
  }
  timer = setInterval(() => (tab.value === 'apps' || tab.value === 'containers') && load(), 8000)
})
onUnmounted(() => clearInterval(timer))
</script>

<style scoped>
.ports { max-width: 220px; word-break: break-all; }
.acc { height: 30px; width: 165px; }
</style>

<template>
  <div class="app">
    <nav class="app-side">
      <button v-for="s in tabs" :key="s.id" class="nav" :class="{ active: tab === s.id }" @click="go(s.id)"><component :is="s.icon" :size="17" />{{ t(s.label) }}</button>
    </nav>
    <section class="app-main">
      <!-- TABLEAU DE BORD -->
      <template v-if="tab === 'dash'">
        <div class="toolbar"><h2>{{ t('Docker') }}</h2><span v-if="info.version" class="badge">v{{ info.version }}</span><div class="grow"></div>
          <button class="btn sm primary" @click="newContainer()"><Plus :size="14" />{{ t('Nouveau conteneur') }}</button>
          <button class="btn sm" @click="load"><RefreshCw :size="14" /></button></div>
        <div class="cards">
          <button class="card stat hover" @click="go('containers')"><span class="k">{{ t('Conteneurs') }}</span><span class="v">{{ info.containers ?? '—' }}</span>
            <span class="tiny"><span class="ok-text">{{ info.running ?? 0 }} {{ t('en marche') }}</span> · {{ info.stopped ?? 0 }} {{ t('arrêtés') }}<template v-if="info.paused"> · {{ info.paused }} {{ t('en pause') }}</template></span></button>
          <button class="card stat hover" @click="go('images')"><span class="k">{{ t('Images') }}</span><span class="v">{{ info.images ?? '—' }}</span></button>
          <button class="card stat hover" @click="go('apps')"><span class="k">{{ t('Applications') }}</span><span class="v">{{ apps.length }}</span></button>
          <div class="card stat"><span class="k">{{ t('Stockage Docker') }}</span><span class="v small">{{ info.driver || '—' }}</span><span class="tiny faint mono">{{ info.root }}</span></div>
        </div>
        <div class="card col">
          <h4>{{ t('Espace utilisé') }}</h4>
          <table class="table small"><thead><tr><th>{{ t('Type') }}</th><th>{{ t('Total') }}</th><th>{{ t('Actifs') }}</th><th>{{ t('Taille') }}</th><th>{{ t('Récupérable') }}</th><th></th></tr></thead>
            <tbody><tr v-for="d in info.df || []" :key="d.Type"><td>{{ dfLabel(d.Type) }}</td><td>{{ d.TotalCount }}</td><td>{{ d.Active }}</td><td>{{ d.Size }}</td><td>{{ d.Reclaimable }}</td>
              <td class="actions"><button class="btn sm" @click="pruneWhat(dfKey(d.Type))"><Eraser :size="14" />{{ t('Nettoyer') }}</button></td></tr></tbody></table>
        </div>
      </template>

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
                  <button class="btn sm" @click="appSettings(a)"><SlidersHorizontal :size="14" />{{ t('Réglages') }}</button>
                  <button class="btn sm icon" @click.stop="openMenu($event, { app: a })"><MoreHorizontal :size="15" /></button>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </template>

      <!-- CONTENEURS -->
      <template v-if="tab === 'containers'">
        <div class="toolbar"><h2>{{ t('Conteneurs') }}</h2><input class="input" style="max-width: 260px" v-model="filter" :placeholder="t('Filtrer…')" />
          <select class="select sm" style="width: auto" v-model="stateFilter"><option value="">{{ t('Tous') }}</option><option value="running">{{ t('En marche') }}</option><option value="exited">{{ t('Arrêtés') }}</option></select>
          <div class="grow"></div>
          <button class="btn sm primary" @click="newContainer()"><Plus :size="14" />{{ t('Nouveau conteneur') }}</button>
          <button class="btn sm" @click="load"><RefreshCw :size="14" /></button></div>
        <div class="table-wrap">
          <table class="table small">
            <thead><tr><th>{{ t('Nom') }}</th><th>Image</th><th>{{ t('État') }}</th><th>Ports</th><th>CPU</th><th>RAM</th><th></th></tr></thead>
            <tbody>
              <tr v-for="c in filtered" :key="c.ID" @contextmenu.prevent="openMenu($event, { c })">
                <td><b>{{ c.Names }}</b><div class="tiny faint mono">{{ c.ID.slice(0, 12) }}<template v-if="projectOf(c)"> · <span class="badge xs">{{ projectOf(c) }}</span></template></div></td>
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
                  <button v-if="c.State === 'running'" class="btn sm icon" :title="t('Console')" @click="console_(c)"><SquareTerminal :size="14" /></button>
                  <button class="btn sm icon" @click.stop="openMenu($event, { c })"><MoreHorizontal :size="15" /></button>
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
            <td class="actions">
              <button class="btn sm" :title="t('Créer un conteneur avec cette image')" @click="newContainer(i.Repository + ':' + i.Tag)"><Play :size="14" />{{ t('Lancer') }}</button>
              <button class="btn sm icon" :title="t('Détails')" @click="inspectAny('images', i.ID)"><Info :size="14" /></button>
              <button class="btn sm danger icon" @click="rmi(i)"><Trash2 :size="14" /></button></td></tr></tbody></table></div>
      </template>

      <!-- VOLUMES -->
      <template v-if="tab === 'volumes'">
        <div class="toolbar"><h2>{{ t('Volumes') }}</h2><div class="grow"></div>
          <input class="input" style="max-width: 200px" v-model.trim="newVol" :placeholder="t('nom du volume')" /><button class="btn primary sm" :disabled="!newVol" @click="createVol"><Plus :size="14" />{{ t('Créer') }}</button>
          <button class="btn sm" @click="pruneWhat('volumes')"><Eraser :size="14" />{{ t('Supprimer les inutilisés') }}</button></div>
        <div class="table-wrap"><table class="table small">
          <thead><tr><th>{{ t('Nom') }}</th><th>Driver</th><th></th></tr></thead>
          <tbody><tr v-for="v in volumes" :key="v.Name"><td class="mono">{{ v.Name }}</td><td>{{ v.Driver }}</td><td class="actions"><button class="btn sm icon" @click="inspectAny('volumes', v.Name)"><Info :size="14" /></button><button class="btn sm danger icon" @click="rmVol(v)"><Trash2 :size="14" /></button></td></tr></tbody></table></div>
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
            <td class="actions"><button class="btn sm" @click="netDetails(n)"><Info :size="14" />{{ t('Conteneurs') }}</button><button v-if="!['bridge', 'host', 'none'].includes(n.Name)" class="btn sm danger icon" @click="rmNet(n)"><Trash2 :size="14" /></button></td></tr></tbody></table></div>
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

    <Modal v-if="logs" :title="t('Journaux — {n}', { n: logs.name })" width="min(1000px,96vw)" @close="closeLogs">
      <div class="row wrap">
        <button class="btn sm" @click="showLogs(logs.c)"><RefreshCw :size="14" />{{ t('Actualiser') }}</button>
        <label class="check small"><input type="checkbox" v-model="logs.live" @change="liveLogs" />{{ t('En direct') }}</label>
        <select class="select sm" style="width: auto" v-model.number="logs.tail" @change="showLogs(logs.c)"><option :value="200">200 {{ t('lignes') }}</option><option :value="1000">1000</option><option :value="5000">5000</option></select>
        <input class="input sm" style="max-width: 220px" v-model="logs.q" :placeholder="t('Rechercher…')" />
        <div class="grow"></div>
        <button class="btn sm" @click="dlLogs"><Download :size="14" />{{ t('Télécharger') }}</button>
      </div>
      <pre ref="logEl" class="log" style="max-height: 62vh">{{ logLines }}</pre>
    </Modal>
    <Modal v-if="topDlg" :title="t('Processus — {n}', { n: topDlg.name })" width="min(1000px,96vw)" @close="topDlg = null">
      <div v-if="topDlg.error" class="notice warn small">{{ topDlg.error }}</div>
      <div class="table-wrap"><table class="table small mono"><thead><tr><th v-for="h in topDlg.head" :key="h">{{ h }}</th></tr></thead>
        <tbody><tr v-for="(r, i) in topDlg.rows" :key="i"><td v-for="(x, j) in r" :key="j">{{ x }}</td></tr></tbody></table></div>
    </Modal>
    <Modal v-if="netDlg" :title="t('Réseau {n}', { n: netDlg.Name })" width="min(760px,96vw)" @close="netDlg = null">
      <div class="tiny muted mono">{{ (netDlg.IPAM?.Config || []).map((c) => c.Subnet + (c.Gateway ? ' → ' + c.Gateway : '')).join(' · ') }} · {{ netDlg.Driver }}</div>
      <table class="table small"><thead><tr><th>{{ t('Conteneur') }}</th><th>IPv4</th><th>MAC</th><th></th></tr></thead>
        <tbody><tr v-for="(c, id) in netDlg.Containers || {}" :key="id"><td><b>{{ c.Name }}</b></td><td class="mono">{{ c.IPv4Address }}</td><td class="mono tiny">{{ c.MacAddress }}</td>
          <td class="actions"><button class="btn sm" @click="netConn(netDlg, c.Name, false)">{{ t('Déconnecter') }}</button></td></tr></tbody></table>
      <div class="row"><select class="select" v-model="netDlg.add"><option value="">{{ t('Connecter un conteneur…') }}</option><option v-for="c in containers" :key="c.ID" :value="c.Names">{{ c.Names }}</option></select>
        <button class="btn primary sm" :disabled="!netDlg.add" @click="netConn(netDlg, netDlg.add, true)">{{ t('Connecter') }}</button></div>
    </Modal>
    <div v-if="menu" class="dropdown glass cmenu" :style="{ left: menu.x + 'px', top: menu.y + 'px' }" @click.stop>
      <template v-if="menu.c">
        <div class="pad small"><b>{{ menu.c.Names }}</b><div class="tiny faint mono">{{ menu.c.Image }}</div></div>
        <button v-if="menu.c.State === 'running'" class="item" @click="run(() => openContainerApp(menu.c.Names, menu.c.Names, '/'))"><AppWindow :size="15" />{{ t('Ouvrir l’interface web') }}</button>
        <button class="item" @click="run(() => editContainer(menu.c))"><SlidersHorizontal :size="15" />{{ t('Modifier (variables, dossiers, ports…)') }}</button>
        <button class="item" @click="run(() => duplicate(menu.c))"><Copy :size="15" />{{ t('Dupliquer') }}</button>
        <button class="item" @click="run(() => cUpdate(menu.c))"><Download :size="15" />{{ t('Mettre à jour l’image') }}</button>
        <div class="sep"></div>
        <button v-if="menu.c.State === 'running'" class="item" @click="run(() => console_(menu.c))"><SquareTerminal :size="15" />{{ t('Console') }}</button>
        <button class="item" @click="run(() => showLogs(menu.c))"><ScrollText :size="15" />{{ t('Journaux') }}</button>
        <button v-if="menu.c.State === 'running'" class="item" @click="run(() => showTop(menu.c))"><ListTree :size="15" />{{ t('Processus') }}</button>
        <button class="item" @click="run(() => inspect(menu.c))"><Info :size="15" />{{ t('Détails (inspect)') }}</button>
        <div class="sep"></div>
        <button v-if="menu.c.State === 'running'" class="item" @click="run(() => cAct(menu.c, 'pause'))"><Pause :size="15" />{{ t('Mettre en pause') }}</button>
        <button v-if="menu.c.State === 'paused'" class="item" @click="run(() => cAct(menu.c, 'unpause'))"><Play :size="15" />{{ t('Reprendre') }}</button>
        <button v-if="menu.c.State === 'running'" class="item" @click="run(() => cAct(menu.c, 'kill'))"><Zap :size="15" />{{ t('Forcer l’arrêt (kill)') }}</button>
        <button class="item danger-text" @click="run(() => cAct(menu.c, 'remove'))"><Trash2 :size="15" />{{ t('Supprimer') }}</button>
      </template>
      <template v-else-if="menu.app">
        <div class="pad small"><b>{{ menu.app.title }}</b></div>
        <button class="item" @click="run(() => appSettings(menu.app))"><SlidersHorizontal :size="15" />{{ t('Réglages') }}</button>
        <button class="item" @click="run(() => openApp(innerApps.appBackups, { key: 'bk:' + menu.app.id, app: menu.app.id, title: t('Sauvegardes et versions — {n}', { n: menu.app.title }) }))"><History :size="15" />{{ t('Sauvegardes et versions') }}</button>
        <button class="item" @click="run(() => editCompose(menu.app))"><FileCode2 :size="15" />{{ t('Modifier le docker-compose') }}</button>
        <button class="item" @click="run(() => appLogs(menu.app))"><ScrollText :size="15" />{{ t('Journaux') }}</button>
        <button class="item" @click="run(() => appConsole(menu.app))"><SquareTerminal :size="15" />{{ t('Console') }}</button>
        <button class="item danger-text" @click="run(() => uninstall(menu.app))"><Trash2 :size="15" />{{ t('Désinstaller') }}</button>
      </template>
    </div>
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
  Gauge, MoreHorizontal, SlidersHorizontal, SquareTerminal, Copy, ListTree, Pause, Zap,
  History,
} from 'lucide-vue-next'
import { api, appUrl } from '../api'
import { toast, toastError, pollJobsSoon, openContainerApp, openApp } from '../store'
import { innerApps } from '../apps'
import { t } from '../i18n'
import Modal from '../components/Modal.vue'

const props = defineProps({ app: String })
const tabs = [
  { id: 'dash', label: 'Tableau de bord', icon: Gauge },
  { id: 'apps', label: 'Applications', icon: LayoutGrid },
  { id: 'containers', label: 'Conteneurs', icon: Boxes },
  { id: 'images', label: 'Images', icon: Layers },
  { id: 'volumes', label: 'Volumes', icon: HardDrive },
  { id: 'networks', label: 'Réseaux', icon: Network },
  { id: 'custom', label: 'Installation perso', icon: Wrench },
]
const tab = ref(props.app ? 'apps' : 'dash')
const info = ref({})
const menu = ref(null)
const topDlg = ref(null)
const netDlg = ref(null)
const newVol = ref('')
const stateFilter = ref('')
const logEl = ref(null)
let logTimer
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

const filtered = computed(() => containers.value.filter((c) => (!filter.value || (c.Names + c.Image).toLowerCase().includes(filter.value.toLowerCase())) && (!stateFilter.value || c.State === stateFilter.value)))
const projectOf = (c) => (c.Labels || '').match(/com\.docker\.compose\.project=([^,]+)/)?.[1]
const logLines = computed(() => { if (!logs.value) return ''; const q = (logs.value.q || '').toLowerCase(); return q ? logs.value.text.split('\n').filter((l) => l.toLowerCase().includes(q)).join('\n') : logs.value.text })
const dfLabel = (k) => ({ Images: t('Images'), Containers: t('Conteneurs'), 'Local Volumes': t('Volumes'), 'Build Cache': t('Cache de construction') })[k] || k
const dfKey = (k) => ({ Images: 'images', Containers: 'containers', 'Local Volumes': 'volumes', 'Build Cache': 'build' })[k]
function openMenu(e, o) { menu.value = { ...o, x: Math.min(e.clientX, innerWidth - 270), y: Math.min(e.clientY, innerHeight - 440) } }
function run(f) { menu.value = null; f() }
function appSettings(a) { openApp(innerApps.appSettings, { key: 'app:' + a.id, app: a.id, title: t('Réglages — {n}', { n: a.title }) }) }
function editContainer(c) {
  const p = projectOf(c)
  if (p && apps.value.some((a) => a.id === p)) return appSettings(apps.value.find((a) => a.id === p))
  openApp(innerApps.appSettings, { key: 'c:' + c.ID, container: c.ID, title: t('Modifier — {n}', { n: c.Names }) })
}
function newContainer(image = '') { openApp(innerApps.appSettings, { key: 'new:' + Date.now(), image, title: t('Nouveau conteneur') }) }
async function duplicate(c) {
  try { const r = await api.get(`/docker/containers/${c.ID}/spec`); r.spec.name = r.spec.name + '-copie'; r.spec.ports = r.spec.ports.map((p) => ({ ...p, host: '' }))
    openApp(innerApps.appSettings, { key: 'new:' + Date.now(), preset: r.spec, title: t('Copie de {n}', { n: c.Names }) }) } catch (e) { toastError(e) }
}
function console_(c) { openApp(innerApps.containerConsole, { key: c.Names, container: c.Names, title: t('Console — {n}', { n: c.Names }) }) }
async function cUpdate(c) { try { await api.post(`/docker/containers/${c.ID}/update`); toast(t('Mise à jour lancée'), 'success'); pollJobsSoon() } catch (e) { toastError(e) } }
async function showTop(c) { try { topDlg.value = { name: c.Names, ...(await api.get(`/docker/containers/${c.ID}/top`)) } } catch (e) { toastError(e) } }
async function appContainers(a) { const all = await api.get('/docker/containers'); return all.filter((c) => projectOf(c) === a.id) }
async function appLogs(a) { try { const cs = await appContainers(a); if (cs.length) showLogs(cs[0]); else toast(t('Aucun conteneur')) } catch (e) { toastError(e) } }
async function appConsole(a) { try { const cs = (await appContainers(a)).filter((c) => c.State === 'running'); if (cs.length) console_(cs[0]); else toast(t('L’application est arrêtée')) } catch (e) { toastError(e) } }
async function pruneWhat(what) {
  const w = { images: t('images'), containers: t('conteneurs arrêtés'), volumes: t('volumes'), networks: t('réseaux'), build: t('cache de construction') }[what]
  if (!confirm(t('Supprimer ce qui n’est plus utilisé ({w}) ?', { w }))) return
  try { const r = await api.post('/docker/prune/what', { what }); toast(r.text || t('Nettoyé'), 'success'); load() } catch (e) { toastError(e) }
}
async function inspectAny(kind, id) { try { insp.value = { Name: id, ...(await api.get(`/docker/inspect/${kind}/${encodeURIComponent(id.replace('sha256:', ''))}`)) } } catch (e) { toastError(e) } }
async function createVol() { try { await api.post('/docker/volumes/new', { name: newVol.value }); newVol.value = ''; load() } catch (e) { toastError(e) } }
async function netDetails(n) { try { netDlg.value = { ...(await api.get('/docker/inspect/networks/' + n.ID)), add: '' }; if (!containers.value.length) containers.value = await api.get('/docker/containers') } catch (e) { toastError(e) } }
async function netConn(n, container, connect) { try { await api.post(`/docker/networks/${n.Id}/connect`, { container, connect }); netDetails({ ID: n.Id }) } catch (e) { toastError(e) } }
function liveLogs() { clearInterval(logTimer); if (logs.value?.live) logTimer = setInterval(() => logs.value && showLogs(logs.value.c, true), 2000) }
function closeLogs() { clearInterval(logTimer); logs.value = null }
function dlLogs() { const a = document.createElement('a'); a.href = URL.createObjectURL(new Blob([logs.value.text], { type: 'text/plain' })); a.download = logs.value.name + '.log'; a.click() }
const stat = (c, k) => stats.value.find((s) => s.Name === c.Names || c.ID.startsWith(s.ID))?.[k] || '—'
const stLabel = (s) => ({ running: t('en marche'), stopped: t('arrêtée'), partial: t('partielle'), unknown: '?' })[s] || s

async function load() {
  try {
    if (tab.value === 'dash') { info.value = await api.get('/docker/info'); apps.value = await api.get('/apps') }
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
async function showLogs(c, keep = false) {
  try {
    const tail = logs.value?.tail || 500
    const r = await api.get(`/docker/containers/${c.ID}/logs?tail=${tail}`)
    if (keep && logs.value) logs.value.text = r.text
    else logs.value = { c, name: c.Names, text: r.text, tail, live: false, q: '' }
    setTimeout(() => { if (logEl.value) logEl.value.scrollTop = logEl.value.scrollHeight }, 30)
  } catch (e) { toastError(e) }
}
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
    if (a) appSettings(a)
  }
  window.addEventListener('click', closeMenu)
  timer = setInterval(() => (tab.value === 'apps' || tab.value === 'containers') && load(), 8000)
})
const closeMenu = () => (menu.value = null)
onUnmounted(() => { clearInterval(timer); clearInterval(logTimer); window.removeEventListener('click', closeMenu) })
</script>

<style scoped>
.ports { max-width: 220px; word-break: break-all; }
.acc { height: 30px; width: 165px; }
.cmenu { position: fixed; right: auto; z-index: 99999; min-width: 250px; }
.badge.xs { font-size: 10px; padding: 0 6px; }
</style>

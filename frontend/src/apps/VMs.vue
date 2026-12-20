<template>
  <div class="app">
    <nav class="app-side">
      <button class="nav" :class="{ active: tab === 'vms' }" @click="tab = 'vms'"><MonitorPlay :size="17" />{{ t('Machines') }}<span class="count">{{ vms.length }}</span></button>
      <button class="nav" :class="{ active: tab === 'nets' }" @click="tab = 'nets'; loadNets()"><Network :size="17" />{{ t('Réseaux virtuels') }}</button>
      <button class="nav" :class="{ active: tab === 'import' }" @click="tab = 'import'"><Import :size="17" />{{ t('Importer') }}</button>
      <div class="sep"></div>
      <button class="nav" @click="newVm"><PlusCircle :size="17" />{{ t('Nouvelle VM') }}</button>
      <button class="nav" @click="tplDlg = true"><Rocket :size="17" />{{ t('Installer en 1 clic') }}</button>
      <div class="sep"></div>
      <div v-if="caps" class="tiny faint caps">
        <div><span class="dot" :class="caps.kvm ? 'ok' : 'danger'"></span> KVM</div>
        <div><span class="dot" :class="caps.uefi ? 'ok' : 'warn'"></span> UEFI</div>
        <div><span class="dot" :class="caps.tpm ? 'ok' : 'warn'"></span> TPM 2.0</div>
        <div><span class="dot" :class="caps.iommu ? 'ok' : 'warn'"></span> IOMMU (passthrough)</div>
      </div>
    </nav>

    <section class="app-main">
      <!-- ============ LISTE ============ -->
      <template v-if="tab === 'vms'">
        <div class="toolbar">
          <h2>{{ t('Machines virtuelles') }}</h2><div class="grow"></div>
          <button class="btn sm" @click="load"><RefreshCw :size="14" /></button>
          <button class="btn sm" @click="tplDlg = true"><Rocket :size="14" />{{ t('Installer en 1 clic') }}</button>
          <button class="btn primary sm" @click="newVm"><Plus :size="14" />{{ t('Nouvelle VM') }}</button>
        </div>
        <div v-if="caps && !caps.kvm" class="notice warn small"><AlertTriangle :size="16" />{{ t('La virtualisation matérielle (VT-x / AMD-V) est désactivée : activez-la dans le BIOS pour de bonnes performances.') }}</div>
        <div v-if="!vms.length" class="empty"><MonitorPlay :size="48" />{{ t('Aucune machine virtuelle') }}<button class="btn primary" @click="newVm">{{ t('Créer ma première VM') }}</button></div>
        <div class="vm-list">
          <div v-for="v in vms" :key="v.name" class="card vm" :class="{ sel: sel && sel.name === v.name }" @click="select(v)">
            <div class="row">
              <div class="app-icon md" :style="{ background: osColor(v.os_type) }"><component :is="osIcon(v.os_type)" :size="22" /></div>
              <div class="col" style="gap: 3px; min-width: 0; flex: 1">
                <div class="row" style="gap: 8px"><b class="ellipsis">{{ v.name }}</b><span class="badge" :class="stateClass(v.state)"><span class="dot" :class="stateClass(v.state)"></span>{{ stateLabel(v.state) }}</span></div>
                <div class="tiny muted">{{ v.vcpus ?? '?' }} vCPU · {{ v.memory_mb ? bytes(v.memory_mb * 1048576) : '?' }}<template v-if="v.ips.length"> · <span class="mono">{{ v.ips.map((i) => i.ip.split('/')[0]).join(', ') }}</span></template></div>
              </div>
              <div class="row" @click.stop>
                <button v-if="v.state !== 'running'" class="btn sm icon" :title="t('Démarrer')" @click="act(v, v.state === 'paused' ? 'resume' : 'start')"><Play :size="15" /></button>
                <template v-else>
                  <button class="btn sm icon" :title="t('Console')" @click="consoleOf(v)"><Monitor :size="15" /></button>
                  <button class="btn sm icon" :title="t('Arrêter proprement')" @click="act(v, 'shutdown')"><Square :size="14" /></button>
                </template>
              </div>
            </div>
          </div>
        </div>

        <!-- détail -->
        <div v-if="detail" class="card col detail">
          <div class="row between wrap">
            <h3>{{ detail.name }}</h3>
            <div class="row wrap">
              <button class="btn sm" :disabled="detail.state !== 'running'" @click="consoleOf(detail)"><Monitor :size="14" />{{ t('Console') }}</button>
              <button class="btn sm" @click="edit(detail)"><SlidersHorizontal :size="14" />{{ t('Configuration') }}</button>
              <div class="menu-wrap">
                <button class="btn sm" @click="powerMenu = !powerMenu"><Power :size="14" />{{ t('Alimentation') }}<ChevronDown :size="13" /></button>
                <div v-if="powerMenu" class="pm glass" @click="powerMenu = false">
                  <button class="item" @click="act(detail, 'start')">{{ t('Démarrer') }}</button>
                  <button class="item" @click="act(detail, 'shutdown')">{{ t('Arrêt propre (ACPI)') }}</button>
                  <button class="item" @click="act(detail, 'reboot')">{{ t('Redémarrer') }}</button>
                  <button class="item" @click="act(detail, 'pause')">{{ t('Mettre en pause') }}</button>
                  <button class="item" @click="act(detail, 'resume')">{{ t('Reprendre') }}</button>
                  <button class="item" @click="act(detail, 'save')">{{ t("Sauvegarder l'état et arrêter") }}</button>
                  <button class="item" @click="act(detail, 'reset')">{{ t('Réinitialiser (reset)') }}</button>
                  <button class="item danger-text" @click="act(detail, 'poweroff')">{{ t("Couper l'alimentation") }}</button>
                </div>
              </div>
              <button class="btn sm" @click="cloneDlg = { name: detail.name + '-clone', linked: false }"><Copy :size="14" />{{ t('Cloner') }}</button>
              <button class="btn sm" @click="exportVm"><PackageOpen :size="14" />{{ t('Exporter') }}</button>
              <button class="btn sm danger" @click="removeVm"><Trash2 :size="14" /></button>
            </div>
          </div>
          <div class="tabs">
            <button v-for="x in ['summary', 'network', 'snapshots', 'xml']" :key="x" class="tab" :class="{ active: dtab === x }" @click="dtab = x">{{ { summary: t('Résumé'), network: t('Réseau & IP'), snapshots: t('Instantanés'), xml: 'XML' }[x] }}</button>
          </div>

          <div v-if="dtab === 'summary' && cfg" class="sum">
            <div class="kv"><span>{{ t('Système') }}</span><b>{{ cfg.os_type }} · {{ cfg.machine }} · {{ cfg.firmware.toUpperCase() }}{{ cfg.secure_boot ? ' + Secure Boot' : '' }}{{ cfg.tpm ? ' + TPM' : '' }}</b></div>
            <div class="kv"><span>{{ t('Processeur') }}</span><b>{{ cfg.sockets * cfg.cores * cfg.threads }} vCPU ({{ cfg.sockets }}×{{ cfg.cores }}×{{ cfg.threads }}) · {{ cfg.cpu_mode }}</b></div>
            <div class="kv"><span>{{ t('Mémoire') }}</span><b>{{ bytes(cfg.memory_mb * 1048576) }}</b></div>
            <div class="kv"><span>{{ t('Disques') }}</span><b><div v-for="(d, i) in cfg.disks" :key="i" class="mono tiny">{{ d.bus }} · {{ d.passthrough ? t('disque physique') : d.size_gb + ' Go ' + d.format }} · {{ d.path }}<template v-if="detail.disks[i]"> ({{ bytes(detail.disks[i].actual_size) }} {{ t('utilisés') }})</template></div></b></div>
            <div class="kv"><span>{{ t('Lecteurs CD') }}</span>
              <div class="col" style="gap: 6px">
                <div v-for="(c, i) in cfg.cdroms" :key="i" class="row wrap">
                  <Disc3 :size="15" />
                  <select class="select sm-sel" :value="c.iso || ''" @change="(e) => changeMedia(i, e.target.value)">
                    <option value="">— {{ t('vide') }} —</option>
                    <option v-for="iso in isos" :key="iso.path" :value="iso.path">{{ iso.name }}</option>
                  </select>
                </div>
                <span v-if="!cfg.cdroms.length" class="muted">—</span>
              </div>
            </div>
            <div class="kv"><span>{{ t('Affichage') }}</span><b>{{ cfg.display }} · {{ cfg.video }}</b></div>
            <div class="kv"><span>{{ t('Périphériques') }}</span><b>{{ cfg.usb.length }} USB · {{ cfg.pci.length }} PCI/GPU</b></div>
            <div class="kv"><span>{{ t('Démarrage auto') }}</span><b>{{ cfg.autostart ? t('oui') : t('non') }}</b></div>
            <div v-if="cfg.description" class="kv"><span>{{ t('Description') }}</span><b>{{ cfg.description }}</b></div>
          </div>
          <div v-else-if="dtab === 'summary'" class="notice warn small">{{ t("Cette VM n'a pas été créée avec nasbyoni : modifiez-la via l'onglet XML.") }}</div>

          <div v-if="dtab === 'network' && cfg" class="col">
            <div v-for="(n, i) in cfg.nics" :key="i" class="card nic">
              <div class="row between wrap">
                <div class="col" style="gap: 3px">
                  <b>{{ t('Carte {n}', { n: i + 1 }) }} — {{ modeLabel(n.mode) }}</b>
                  <span class="tiny muted mono">{{ n.mac }} · {{ n.model }} · {{ n.mode === 'bridged' ? n.bridge : n.network }}</span>
                  <span class="small">{{ t('IP actuelle') }} : <b class="mono">{{ ipOf(n) || t('inconnue (VM éteinte ou sans agent)') }}</b></span>
                </div>
                <button class="btn sm primary" @click="openIp(i, n)"><Pencil :size="14" />{{ t("Changer l'IP") }}</button>
              </div>
            </div>
            <div class="notice info small"><Info :size="16" />{{ t("Pour une IP fixe sur un réseau NAT / privé hôte, le NAS réserve l'adresse dans son DHCP. En mode pont ou interne, l'IP est configurée directement dans la VM grâce à l'agent invité QEMU (qemu-guest-agent / virtio-win).") }}</div>
          </div>

          <div v-if="dtab === 'snapshots'" class="col">
            <div class="row"><input class="input" v-model="snapName" :placeholder="t('nom de l’instantané')" style="max-width: 240px" /><input class="input" v-model="snapDesc" :placeholder="t('description (optionnel)')" /><button class="btn primary" :disabled="!snapName" @click="snapCreate"><Camera :size="14" />{{ t('Prendre') }}</button></div>
            <div v-if="!detail.snapshots.length" class="muted small">{{ t('Aucun instantané') }}</div>
            <div v-for="s in detail.snapshots" :key="s.name" class="card row snap">
              <Camera :size="16" />
              <div class="col" style="gap: 2px; flex: 1">
                <b>{{ s.name }} <span v-if="s.current" class="badge accent">{{ t('actuel') }}</span></b>
                <span class="tiny muted">{{ date(s.created) }} · {{ s.state }}<template v-if="s.parent"> · {{ t('parent') }} {{ s.parent }}</template></span>
                <span v-if="s.description" class="tiny">{{ s.description }}</span>
              </div>
              <button class="btn sm" @click="snapRevert(s)"><History :size="14" />{{ t('Restaurer') }}</button>
              <button class="btn sm danger icon" @click="snapDelete(s)"><Trash2 :size="14" /></button>
            </div>
          </div>

          <div v-if="dtab === 'xml'" class="col">
            <textarea class="input" rows="22" v-model="xml" spellcheck="false"></textarea>
            <div class="row"><span class="tiny warn-text">{{ t('Mode expert : le XML libvirt est appliqué tel quel.') }}</span><div class="grow"></div><button class="btn primary sm" @click="saveXml">{{ t('Enregistrer le XML') }}</button></div>
          </div>
        </div>
      </template>

      <!-- ============ RÉSEAUX ============ -->
      <template v-if="tab === 'nets'">
        <div class="toolbar"><h2>{{ t('Réseaux virtuels') }}</h2><div class="grow"></div><button class="btn primary sm" @click="netDlg = { name: '', mode: 'hostonly', address: '192.168.60.1', prefix: 24, dhcp: true }"><Plus :size="14" />{{ t('Nouveau réseau') }}</button></div>
        <div class="notice info small"><Info :size="16" /><div>
          <b>NAT</b> — {{ t("la VM sort sur Internet via le NAS, invisible du réseau local (comme VirtualBox NAT).") }}<br />
          <b>{{ t('Pont') }}</b> — {{ t('la VM est sur votre réseau local et reçoit une IP de votre box.') }}<br />
          <b>{{ t('Privé hôte') }}</b> — {{ t('réseau entre le NAS et les VM, sans Internet.') }}<br />
          <b>{{ t('Interne') }}</b> — {{ t('uniquement entre VM.') }}
        </div></div>
        <div class="cards">
          <div v-for="n in nets" :key="n.name" class="card col">
            <div class="row between"><b>{{ n.name }}</b><span class="badge" :class="n.active ? 'ok' : ''">{{ modeLabel(n.mode) }}</span></div>
            <div class="tiny muted mono" v-if="n.address">{{ n.address }} / {{ n.netmask }}</div>
            <div class="tiny muted" v-if="n.dhcp_start">DHCP {{ n.dhcp_start }} → {{ n.dhcp_end }}</div>
            <div v-if="n.note" class="tiny muted">{{ t(n.note) }}</div>
            <div v-if="n.reservations && n.reservations.length" class="col tiny" style="gap: 4px">
              <b>{{ t('IP réservées') }}</b>
              <div v-for="r in n.reservations" :key="r.mac" class="row"><span class="mono">{{ r.ip }}</span><span class="muted">{{ r.name }} {{ r.mac }}</span><button class="btn sm ghost icon right" @click="freeRes(n, r)"><X :size="13" /></button></div>
            </div>
            <div class="row" v-if="n.mode !== 'bridged' && n.name !== 'default'"><div class="grow"></div><button class="btn sm danger" @click="delNet(n)">{{ t('Supprimer') }}</button></div>
          </div>
        </div>
      </template>

      <!-- ============ IMPORT ============ -->
      <template v-if="tab === 'import'">
        <h2>{{ t('Importer une VM') }}</h2>
        <div class="notice info small"><Info :size="16" />{{ t('Importez une VM VirtualBox (.ova, .vdi), VMware (.vmdk), Hyper-V (.vhd/.vhdx) ou une image .qcow2/.img. Placez le fichier dans /DATA/ISOs (Gestionnaire ISO) ou n’importe quel dossier.') }}</div>
        <div class="form cols-2 card">
          <div class="field span-2"><label>{{ t('Fichier à importer') }}</label>
            <select class="select" v-model="imp.source"><option v-for="i in isos.filter((x) => x.ext !== 'iso')" :key="i.path" :value="i.path">{{ i.name }} ({{ bytes(i.size) }})</option></select>
            <input class="input" v-model="imp.source" :placeholder="t('ou chemin complet, ex. /DATA/Downloads/ma-vm.ova')" />
          </div>
          <div class="field"><label>{{ t('Nom') }}</label><input class="input" v-model="imp.name" /></div>
          <div class="field"><label>{{ t('Système') }}</label><select class="select" v-model="imp.os_type"><option value="linux">Linux</option><option value="windows">Windows</option><option value="other">{{ t('Autre') }}</option></select></div>
          <div class="field"><label>{{ t('Mémoire (Mo)') }}</label><input class="input" type="number" v-model.number="imp.memory_mb" /></div>
          <div class="field"><label>{{ t('Cœurs') }}</label><input class="input" type="number" v-model.number="imp.cores" /></div>
          <div class="field"><label>{{ t('Micrologiciel') }}</label><select class="select" v-model="imp.firmware"><option value="bios">BIOS</option><option value="uefi">UEFI</option></select></div>
          <div class="field"><label>{{ t('Réseau') }}</label><select class="select" v-model="imp.net"><option value="nat">NAT</option><option value="bridged">{{ t('Pont (réseau local)') }}</option></select></div>
          <div class="span-2 row"><div class="grow"></div><button class="btn primary" :disabled="!imp.source || !imp.name" @click="doImport">{{ t('Importer') }}</button></div>
        </div>
      </template>
    </section>

    <!-- changer l'IP -->
    <VmTemplates v-if="tplDlg" @close="tplDlg = false" @started="tplDlg = false; setTimeout(load, 3000)" />
    <Modal v-if="ipDlg" :title="t('Changer l’IP — carte {n}', { n: ipDlg.nic + 1 })" @close="ipDlg = null">
      <div class="field"><label>{{ t('Méthode') }}</label>
        <select class="select" v-model="ipDlg.method">
          <option v-if="ipDlg.mode === 'nat' || ipDlg.mode === 'hostonly'" value="reserve">{{ t('IP fixe réservée par le DHCP du NAS (conseillé)') }}</option>
          <option value="static">{{ t('IP fixe configurée dans la VM (agent invité)') }}</option>
          <option value="dhcp">{{ t('IP automatique (DHCP)') }}</option>
        </select>
      </div>
      <div v-if="ipDlg.method !== 'dhcp'" class="form cols-2">
        <div class="field"><label>{{ t('Adresse IP') }}</label><input class="input mono" v-model.trim="ipDlg.ip" placeholder="192.168.1.50" /></div>
        <div v-if="ipDlg.method === 'static'" class="field"><label>{{ t('Préfixe (masque)') }}</label><input class="input" type="number" v-model.number="ipDlg.prefix" /></div>
        <div v-if="ipDlg.method === 'static'" class="field"><label>{{ t('Passerelle') }}</label><input class="input mono" v-model.trim="ipDlg.gateway" placeholder="192.168.1.1" /></div>
        <div v-if="ipDlg.method === 'static'" class="field"><label>DNS</label><input class="input mono" v-model.trim="ipDlg.dns" placeholder="1.1.1.1, 9.9.9.9" /></div>
      </div>
      <div v-if="ipDlg.err" class="notice danger small">{{ ipDlg.err }}</div>
      <template #footer>
        <button class="btn" @click="ipDlg = null">{{ t('Annuler') }}</button>
        <button class="btn primary" :disabled="busy" @click="applyIp"><span v-if="busy" class="spinner"></span>{{ t('Appliquer') }}</button>
      </template>
    </Modal>

    <Modal v-if="netDlg" :title="t('Nouveau réseau virtuel')" @close="netDlg = null">
      <div class="form cols-2">
        <div class="field"><label>{{ t('Nom') }}</label><input class="input" v-model.trim="netDlg.name" /></div>
        <div class="field"><label>{{ t('Type') }}</label><select class="select" v-model="netDlg.mode"><option value="nat">NAT</option><option value="hostonly">{{ t('Privé hôte') }}</option><option value="internal">{{ t('Interne') }}</option></select></div>
        <template v-if="netDlg.mode !== 'internal'">
          <div class="field"><label>{{ t('Adresse du NAS sur ce réseau') }}</label><input class="input mono" v-model.trim="netDlg.address" /></div>
          <div class="field"><label>{{ t('Préfixe') }}</label><input class="input" type="number" v-model.number="netDlg.prefix" /></div>
          <label class="check span-2"><input type="checkbox" v-model="netDlg.dhcp" />{{ t('Serveur DHCP') }}</label>
        </template>
      </div>
      <template #footer><button class="btn" @click="netDlg = null">{{ t('Annuler') }}</button><button class="btn primary" @click="createNet">{{ t('Créer') }}</button></template>
    </Modal>

    <Modal v-if="cloneDlg" :title="t('Cloner la VM')" @close="cloneDlg = null">
      <div class="field"><label>{{ t('Nom du clone') }}</label><input class="input" v-model.trim="cloneDlg.name" /></div>
      <label class="check"><input type="checkbox" v-model="cloneDlg.linked" />{{ t('Clone lié (instantané, partage le disque d’origine)') }}</label>
      <template #footer><button class="btn" @click="cloneDlg = null">{{ t('Annuler') }}</button><button class="btn primary" @click="doClone">{{ t('Cloner') }}</button></template>
    </Modal>
  </div>
</template>

<script setup>
import { computed, onMounted, onUnmounted, reactive, ref } from 'vue'
import {
  MonitorPlay, Network, Import, PlusCircle, Plus, RefreshCw, AlertTriangle, Play, Square, Monitor, SlidersHorizontal,
  Power, ChevronDown, Copy, PackageOpen, Trash2, Disc3, Pencil, Info, Camera, History, X, Laptop, Server, Box,
} from 'lucide-vue-next'
import { Rocket } from 'lucide-vue-next'
import VmTemplates from './VmTemplates.vue'
import { api, bytes, date } from '../api'
import { openApp, toast, toastError, pollJobsSoon } from '../store'
import { innerApps } from '../apps'
import { t } from '../i18n'
import Modal from '../components/Modal.vue'

const tab = ref('vms')
const vms = ref([])
const sel = ref(null)
const detail = ref(null)
const dtab = ref('summary')
const caps = ref(null)
const isos = ref([])
const nets = ref([])
const xml = ref('')
const powerMenu = ref(false)
const snapName = ref('')
const snapDesc = ref('')
const ipDlg = ref(null)
const netDlg = ref(null)
const cloneDlg = ref(null)
const busy = ref(false)
const tplDlg = ref(false)
const setTimeout = window.setTimeout.bind(window)
const imp = reactive({ source: '', name: '', os_type: 'linux', memory_mb: 2048, cores: 2, firmware: 'bios', net: 'nat' })
const cfg = computed(() => detail.value?.config)

const osIcon = (o) => (o === 'windows' ? Laptop : o === 'linux' ? Server : Box)
const osColor = (o) => (o === 'windows' ? 'linear-gradient(135deg,#0078d4,#38b6ff)' : o === 'linux' ? 'linear-gradient(135deg,#f7b733,#fc4a1a)' : 'linear-gradient(135deg,#8e9eab,#5f6c7b)')
const stateClass = (s) => (s === 'running' ? 'ok' : s === 'paused' ? 'warn' : s.includes('shut') ? '' : 'danger')
const stateLabel = (s) => ({ running: t('allumée'), 'shut off': t('éteinte'), paused: t('en pause'), 'in shutdown': t('arrêt…'), crashed: t('plantée') })[s] || s
const modeLabel = (m) => ({ nat: 'NAT', bridged: t('Pont'), hostonly: t('Privé hôte'), internal: t('Interne') })[m] || m
const ipOf = (n) => (detail.value?.ips || []).find((i) => i.mac?.toLowerCase() === n.mac.toLowerCase())?.ip

async function load() {
  try {
    vms.value = await api.get('/vms')
    if (sel.value) await select(vms.value.find((v) => v.name === sel.value.name) || null, true)
  } catch (e) { toastError(e) }
}
async function select(v, keepTab) {
  sel.value = v
  if (!v) { detail.value = null; return }
  if (!keepTab) dtab.value = 'summary'
  try {
    detail.value = await api.get('/vms/' + v.name)
    if (!keepTab || dtab.value !== 'xml') xml.value = detail.value.xml
  } catch (e) { toastError(e) }
}
async function act(v, action) {
  powerMenu.value = false
  try { await api.post(`/vms/${v.name}/action`, { action }); setTimeout(load, 800) } catch (e) { toastError(e) }
}
const consoleOf = (v) => openApp(innerApps.vmConsole, { key: v.name, name: v.name, title: t('Console') + ' — ' + v.name })
const newVm = () => openApp(innerApps.vmEditor, { key: 'new', title: t('Nouvelle VM'), onSaved: load })
const edit = (v) => openApp(innerApps.vmEditor, { key: v.name, name: v.name, title: t('Configuration') + ' — ' + v.name, onSaved: load })

async function changeMedia(index, iso) {
  try { await api.post(`/vms/${detail.value.name}/media`, { index, iso: iso || null }); toast(iso ? t('ISO insérée') : t('Lecteur éjecté'), 'success'); select(sel.value, true) } catch (e) { toastError(e) }
}
async function removeVm() {
  const n = detail.value.name
  if (!confirm(t('Supprimer la VM « {n} » ?', { n }))) return
  const disks = confirm(t('Supprimer aussi ses disques virtuels ? (Annuler = garder les fichiers)'))
  try { await api.del(`/vms/${n}?disks=${disks}`); toast(t('VM supprimée'), 'success'); sel.value = null; detail.value = null; load() } catch (e) { toastError(e) }
}
async function exportVm() {
  try { await api.post(`/vms/${detail.value.name}/export`); toast(t('Export lancé vers /DATA/Backups/VMs'), 'success'); pollJobsSoon() } catch (e) { toastError(e) }
}
async function doClone() {
  try { await api.post(`/vms/${detail.value.name}/clone`, { new_name: cloneDlg.value.name, linked: cloneDlg.value.linked }); toast(t('Clonage lancé'), 'success'); pollJobsSoon(); cloneDlg.value = null } catch (e) { toastError(e) }
}
async function snapCreate() {
  try { await api.post(`/vms/${detail.value.name}/snapshots`, { name: snapName.value, description: snapDesc.value }); snapName.value = ''; snapDesc.value = ''; toast(t('Instantané créé'), 'success'); select(sel.value, true) } catch (e) { toastError(e) }
}
async function snapRevert(s) {
  if (!confirm(t('Restaurer « {n} » ? L’état actuel non sauvegardé sera perdu.', { n: s.name }))) return
  try { await api.post(`/vms/${detail.value.name}/snapshots/${s.name}/revert`); toast(t('Instantané restauré'), 'success'); load() } catch (e) { toastError(e) }
}
async function snapDelete(s) {
  if (!confirm(t('Supprimer l’instantané « {n} » ?', { n: s.name }))) return
  try { await api.del(`/vms/${detail.value.name}/snapshots/${s.name}`); select(sel.value, true) } catch (e) { toastError(e) }
}
async function saveXml() {
  try { await api.put(`/vms/${detail.value.name}/xml`, { xml: xml.value }); toast(t('XML enregistré'), 'success'); select(sel.value, true) } catch (e) { toastError(e) }
}
function openIp(i, n) {
  ipDlg.value = { nic: i, mode: n.mode, method: n.mode === 'nat' || n.mode === 'hostonly' ? 'reserve' : 'static', ip: (ipOf(n) || '').split('/')[0], prefix: 24, gateway: '', dns: '', err: '' }
}
async function applyIp() {
  busy.value = true
  ipDlg.value.err = ''
  try {
    const r = await api.post(`/vms/${detail.value.name}/ip`, ipDlg.value)
    toast(r.message, 'success', 8000)
    ipDlg.value = null
    setTimeout(() => select(sel.value, true), 3000)
  } catch (e) { ipDlg.value.err = e.message } finally { busy.value = false }
}
async function loadNets() { try { nets.value = await api.get('/vms/networks') } catch (e) { toastError(e) } }
async function createNet() {
  try { await api.post('/vms/networks', netDlg.value); netDlg.value = null; loadNets() } catch (e) { toastError(e) }
}
async function delNet(n) { if (confirm(t('Supprimer le réseau {n} ?', { n: n.name }))) try { await api.del('/vms/networks/' + n.name); loadNets() } catch (e) { toastError(e) } }
async function freeRes(n, r) { try { await api.del(`/vms/networks/${n.name}/reservations/${r.mac}`); loadNets() } catch (e) { toastError(e) } }
async function doImport() {
  const config = {
    name: imp.name, os_type: imp.os_type, memory_mb: imp.memory_mb, cores: imp.cores, firmware: imp.firmware,
    machine: 'q35', nics: [{ mode: imp.net }], cdroms: [{}], tpm: imp.os_type === 'windows' && imp.firmware === 'uefi',
  }
  try { await api.post('/vms/import', { source: imp.source, config }); toast(t('Import lancé'), 'success'); pollJobsSoon(); tab.value = 'vms' } catch (e) { toastError(e) }
}

let timer
const onJob = (e) => { if (e.detail.kind === 'vm') load() }
onMounted(async () => {
  load()
  api.get('/vms/host/caps').then((c) => (caps.value = c)).catch(() => {})
  api.get('/isos').then((i) => (isos.value = i)).catch(() => {})
  timer = setInterval(load, 6000)
  window.addEventListener('nb-job-done', onJob)
})
onUnmounted(() => { clearInterval(timer); window.removeEventListener('nb-job-done', onJob) })
</script>

<style scoped>
.caps { display: flex; flex-direction: column; gap: 6px; padding: 6px 10px; }
.caps .dot { margin-right: 6px; }
.vm-list { display: grid; grid-template-columns: repeat(auto-fill, minmax(320px, 1fr)); gap: 10px; }
.vm { cursor: pointer; padding: 12px; transition: border-color .15s; }
.vm:hover { border-color: var(--border-strong); }
.vm.sel { border-color: var(--accent); background: color-mix(in srgb, var(--accent) 10%, transparent); }
.detail { gap: 14px; }
.sum { display: flex; flex-direction: column; gap: 2px; }
.kv { display: grid; grid-template-columns: 160px 1fr; gap: 12px; padding: 8px 0; border-bottom: 1px solid var(--border); }
.kv > span { color: var(--muted); }
.sm-sel { height: 30px; max-width: 360px; }
.nic { padding: 12px; }
.snap { padding: 10px 12px; }
.menu-wrap { position: relative; }
.pm { position: absolute; top: 38px; right: 0; z-index: 10; padding: 6px; border-radius: 12px; min-width: 240px; background: var(--glass-strong); display: flex; flex-direction: column; }
.item { display: block; text-align: left; padding: 8px 10px; border-radius: 8px; background: none; border: none; color: inherit; font: inherit; cursor: pointer; }
.item:hover { background: var(--panel-2); }
@media (max-width: 760px) { .kv { grid-template-columns: 1fr; gap: 2px; } }
</style>

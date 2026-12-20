<template>
  <div class="app" v-if="c">
    <nav class="app-side">
      <button v-for="s in sections" :key="s.id" class="nav" :class="{ active: sec === s.id }" @click="sec = s.id"><component :is="s.icon" :size="16" />{{ t(s.label) }}</button>
      <div class="grow"></div>
      <div class="sep"></div>
      <button class="btn primary" :disabled="busy" @click="save"><span v-if="busy" class="spinner"></span><Save v-else :size="15" />{{ isNew ? t('Créer la VM') : t('Enregistrer') }}</button>
    </nav>

    <section class="app-main">
      <!-- GÉNÉRAL -->
      <template v-if="sec === 'general'">
        <h3>{{ t('Général') }}</h3>
        <div v-if="isNew" class="col">
          <span class="label">{{ t('Modèle de départ') }}</span>
          <div class="presets">
            <button v-for="p in presets" :key="p.id" class="card hover preset" :class="{ sel: preset === p.id }" @click="applyPreset(p)">
              <b>{{ p.label }}</b><span class="tiny muted">{{ t(p.hint) }}</span>
            </button>
          </div>
        </div>
        <div class="form cols-2">
          <div class="field"><label>{{ t('Nom') }}</label><input class="input" v-model.trim="c.name" :disabled="!isNew" /></div>
          <div class="field"><label>{{ t('Type de système') }}</label>
            <select class="select" v-model="c.os_type"><option value="linux">Linux</option><option value="windows">Windows</option><option value="other">{{ t('Autre (BSD, routeur…)') }}</option></select></div>
          <div class="field span-2"><label>{{ t('Description') }}</label><input class="input" v-model="c.description" /></div>
          <label class="check span-2"><input type="checkbox" v-model="c.autostart" />{{ t('Démarrer automatiquement avec le NAS') }}</label>
          <template v-if="c.autostart">
            <div class="field"><label>{{ t('Ordre de démarrage') }}</label><input class="input" type="number" min="0" max="99" v-model.number="c.autostart_order" /><span class="tiny faint">{{ t('0 = sans ordre ; 1 démarre avant 2…') }}</span></div>
            <div class="field"><label>{{ t('Attendre avant de la démarrer (secondes)') }}</label><input class="input" type="number" min="0" max="3600" v-model.number="c.autostart_delay" /></div>
          </template>
          <label class="check span-2"><input type="checkbox" v-model="c.keep_running" />{{ t('Toujours allumée : la relancer si elle s’arrête sans que vous l’ayez demandé') }}</label>
          <div class="field"><label>{{ t('Si le système invité plante') }}</label>
            <select class="select" v-model="c.on_crash"><option value="restart">{{ t('Redémarrer la VM') }}</option><option value="destroy">{{ t('L’arrêter') }}</option></select></div>
          <label class="check"><input type="checkbox" v-model="c.watchdog" />{{ t('Chien de garde : redémarrer si l’invité se fige') }}</label>
        </div>
      </template>

      <!-- SYSTÈME -->
      <template v-if="sec === 'system'">
        <h3>{{ t('Système') }}</h3>
        <div class="form cols-2">
          <div class="field"><label>{{ t('Mémoire vive') }} — {{ bytes(c.memory_mb * 1048576) }}</label>
            <input type="range" min="256" :max="maxMem" step="256" v-model.number="c.memory_mb" />
            <input class="input" type="number" v-model.number="c.memory_mb" />
            <span class="hint">{{ t('Mo · le NAS dispose de {m}', { m: bytes((info?.mem_total || 0)) }) }}</span></div>
          <div class="field"><label>{{ t('Carte mère (chipset)') }}</label>
            <select class="select" v-model="c.machine"><option value="q35">Q35 ({{ t('moderne, PCIe') }})</option><option value="pc">i440FX ({{ t('ancien, compatibilité') }})</option></select></div>
          <div class="field"><label>{{ t('Micrologiciel') }}</label>
            <select class="select" v-model="c.firmware"><option value="uefi">UEFI</option><option value="bios">BIOS ({{ t('Legacy') }})</option></select></div>
          <div class="field"><label>{{ t('Horloge') }}</label>
            <select class="select" v-model="c.clock"><option value="utc">UTC</option><option value="localtime">{{ t('Heure locale (Windows)') }}</option></select></div>
          <label class="check"><input type="checkbox" v-model="c.secure_boot" :disabled="c.firmware !== 'uefi' || c.machine !== 'q35'" />Secure Boot</label>
          <label class="check"><input type="checkbox" v-model="c.tpm" />{{ t('Puce TPM 2.0 (Windows 11)') }}</label>
          <label class="check"><input type="checkbox" v-model="c.balloon" />{{ t('Mémoire dynamique (ballooning)') }}</label>
          <label class="check"><input type="checkbox" v-model="c.hugepages" />{{ t('Pages mémoire géantes (hugepages)') }}</label>
          <label class="check"><input type="checkbox" v-model="c.hyperv" />{{ t('Optimisations Hyper-V (Windows)') }}</label>
        </div>
      </template>

      <!-- PROCESSEUR -->
      <template v-if="sec === 'cpu'">
        <h3>{{ t('Processeur') }}</h3>
        <div class="form cols-3">
          <div class="field"><label>{{ t('Sockets') }}</label><input class="input" type="number" min="1" v-model.number="c.sockets" /></div>
          <div class="field"><label>{{ t('Cœurs par socket') }}</label><input class="input" type="number" min="1" v-model.number="c.cores" /></div>
          <div class="field"><label>{{ t('Threads par cœur') }}</label><input class="input" type="number" min="1" max="2" v-model.number="c.threads" /></div>
        </div>
        <div class="notice small" :class="vcpus > (caps?.host_threads || 99) ? 'warn' : 'info'">
          {{ t('Total : {n} vCPU (le NAS a {h} threads)', { n: vcpus, h: caps?.host_threads || '?' }) }}
        </div>
        <div class="form cols-2">
          <div class="field"><label>{{ t('Mode CPU') }}</label>
            <select class="select" v-model="c.cpu_mode"><option value="host-passthrough">host-passthrough ({{ t('performances max') }})</option><option value="host-model">host-model</option><option value="qemu64">qemu64 ({{ t('compatibilité') }})</option></select></div>
          <label class="check"><input type="checkbox" v-model="c.nested_virt" />{{ t('Virtualisation imbriquée (VM dans la VM)') }}</label>
        </div>
      </template>

      <!-- AFFICHAGE -->
      <template v-if="sec === 'display'">
        <h3>{{ t('Affichage & son') }}</h3>
        <div class="form cols-2">
          <div class="field"><label>{{ t('Écran') }}</label>
            <select class="select" v-model="c.display"><option value="vnc">{{ t('Console web (VNC)') }}</option><option value="spice">{{ t('Console web + SPICE (virt-viewer)') }}</option><option value="none">{{ t('Aucun (serveur / GPU dédié)') }}</option></select></div>
          <div class="field"><label>{{ t('Carte graphique') }}</label>
            <select class="select" v-model="c.video"><option value="virtio">VirtIO ({{ t('conseillé Linux') }})</option><option value="qxl">QXL ({{ t('conseillé Windows + SPICE') }})</option><option value="vga">VGA ({{ t('standard') }})</option><option value="bochs">Bochs</option><option value="cirrus">Cirrus</option><option value="none">{{ t('Aucune') }}</option></select></div>
          <div class="field"><label>{{ t('Mémoire vidéo (Mo)') }}</label><input class="input" type="number" v-model.number="c.vram_mb" /></div>
          <div class="field"><label>{{ t('Carte son') }}</label>
            <select class="select" v-model="c.sound"><option value="">{{ t('Aucune') }}</option><option value="ich9">Intel HDA (ICH9)</option><option value="ich6">Intel HDA (ICH6)</option><option value="ac97">AC97</option></select></div>
        </div>
      </template>

      <!-- STOCKAGE -->
      <template v-if="sec === 'storage'">
        <div class="row between"><h3>{{ t('Stockage') }}</h3>
          <div class="row"><button class="btn sm" @click="addDisk"><Plus :size="14" />{{ t('Disque') }}</button><button class="btn sm" @click="c.cdroms.push({ iso: null, bus: 'sata' })"><Plus :size="14" />{{ t('Lecteur CD') }}</button></div></div>
        <div v-for="(d, i) in c.disks" :key="'d' + i" class="card dev">
          <div class="row between"><b><HardDrive :size="15" /> {{ t('Disque {n}', { n: i + 1 }) }}</b><button class="btn sm danger icon" @click="c.disks.splice(i, 1)"><Trash2 :size="13" /></button></div>
          <div class="form cols-4">
            <div class="field"><label>{{ t('Source') }}</label>
              <select class="select" v-model="d.passthrough"><option :value="false">{{ t('Fichier image') }}</option><option :value="true">{{ t('Disque physique') }}</option></select></div>
            <template v-if="!d.passthrough">
              <div class="field"><label>{{ t('Taille (Go)') }}</label>
                <div v-if="origPath(d)" class="row" style="gap: 6px"><input class="input" type="number" :min="origPath(d).size_gb" v-model.number="d.newSize" :placeholder="String(d.size_gb)" />
                  <button class="btn sm" :disabled="!d.newSize || d.newSize <= origPath(d).size_gb" :title="t('Agrandir maintenant (même VM allumée)')" @click="resizeDisk(i, d)"><Expand :size="14" /></button></div>
                <input v-else class="input" type="number" min="1" v-model.number="d.size_gb" /></div>
              <div class="field"><label>{{ t('Format') }}</label><select class="select" v-model="d.format" :disabled="!!origPath(d)"><option value="qcow2">qcow2 ({{ t('instantanés') }})</option><option value="raw">raw ({{ t('rapide') }})</option></select></div>
            </template>
            <div v-else class="field span-2"><label>{{ t('Disque physique') }}</label>
              <select class="select" v-model="d.path"><option v-for="h in hostDisks" :key="h.path" :value="h.path">{{ h.model }} — {{ h.path }} ({{ bytes(h.size) }})</option></select></div>
            <div class="field"><label>{{ t('Contrôleur') }}</label><select class="select" v-model="d.bus"><option value="virtio">VirtIO ({{ t('rapide') }})</option><option value="scsi">VirtIO-SCSI</option><option value="sata">SATA</option><option value="ide">IDE</option><option value="usb">USB</option></select></div>
            <div class="field"><label>{{ t('Cache') }}</label><select class="select" v-model="d.cache"><option value="writeback">writeback</option><option value="none">none</option><option value="writethrough">writethrough</option><option value="unsafe">unsafe</option></select></div>
            <div class="field"><label>{{ t('Ordre de démarrage') }}</label><input class="input" type="number" min="0" :value="d.boot_order || ''" @input="(e) => (d.boot_order = +e.target.value || null)" /></div>
            <label class="check"><input type="checkbox" v-model="d.discard" />TRIM / discard (SSD)</label>
            <div v-if="d.path && !d.passthrough" class="span-all mono tiny muted">{{ d.path }}</div>
          </div>
          <div v-if="c.os_type === 'windows' && d.bus === 'virtio'" class="tiny warn-text">{{ t('Windows a besoin des pilotes virtio-win pendant l’installation (ajoutez virtio-win.iso en 2e lecteur CD) ou choisissez SATA.') }}</div>
        </div>
        <div v-for="(cd, i) in c.cdroms" :key="'c' + i" class="card dev">
          <div class="row between"><b><Disc3 :size="15" /> {{ t('Lecteur CD {n}', { n: i + 1 }) }}</b><button class="btn sm danger icon" @click="c.cdroms.splice(i, 1)"><Trash2 :size="13" /></button></div>
          <div class="form cols-3">
            <div class="field span-2"><label>ISO</label>
              <select class="select" v-model="cd.iso"><option :value="null">— {{ t('vide') }} —</option><option v-for="iso in isos.filter((x) => x.ext === 'iso' || x.ext === 'img')" :key="iso.path" :value="iso.path">{{ iso.name }}</option></select></div>
            <div class="field"><label>{{ t('Contrôleur') }}</label><select class="select" v-model="cd.bus"><option value="sata">SATA</option><option value="ide">IDE</option><option value="scsi">SCSI</option></select></div>
            <div class="field"><label>{{ t('Ordre de démarrage') }}</label><input class="input" type="number" min="0" :value="cd.boot_order || ''" @input="(e) => (cd.boot_order = +e.target.value || null)" /></div>
          </div>
        </div>
        <div v-if="!isos.length" class="notice info small">{{ t('Aucune ISO : ajoutez-en avec l’application ISO.') }}</div>
      </template>

      <!-- RÉSEAU -->
      <template v-if="sec === 'network'">
        <div class="row between"><h3>{{ t('Réseau') }}</h3><button class="btn sm" @click="c.nics.push({ mode: 'nat', network: 'default', bridge: 'br0', model: 'virtio', mac: '', connected: true })"><Plus :size="14" />{{ t('Carte réseau') }}</button></div>
        <div v-for="(n, i) in c.nics" :key="i" class="card dev">
          <div class="row between"><b><Network :size="15" /> {{ t('Carte {n}', { n: i + 1 }) }}</b><button class="btn sm danger icon" @click="c.nics.splice(i, 1)"><Trash2 :size="13" /></button></div>
          <div class="form cols-3">
            <div class="field"><label>{{ t('Mode d’accès') }}</label>
              <select class="select" v-model="n.mode" @change="fixNic(n)">
                <option value="nat">NAT</option><option value="bridged">{{ t('Accès par pont (réseau local)') }}</option>
                <option value="hostonly">{{ t('Réseau privé hôte') }}</option><option value="internal">{{ t('Réseau interne') }}</option>
              </select></div>
            <div v-if="n.mode !== 'bridged'" class="field"><label>{{ t('Réseau') }}</label>
              <select class="select" v-model="n.network"><option v-for="x in nets.filter((x) => x.mode === n.mode || (n.mode === 'nat' && x.mode === 'nat'))" :key="x.name" :value="x.name">{{ x.name }}</option><option v-if="!nets.find((x) => x.name === n.network)" :value="n.network">{{ n.network }} ({{ t('sera créé') }})</option></select></div>
            <div v-else class="field"><label>{{ t('Pont (carte réseau de l’hôte)') }}</label>
              <select class="select" v-model="n.bridge"><option v-for="x in nets.filter((x) => x.mode === 'bridged')" :key="x.name" :value="x.bridge" :title="x.note">{{ x.name }} — {{ x.note }}</option><option v-if="!nets.find((x) => x.mode === 'bridged' && x.bridge === n.bridge)" :value="n.bridge">{{ n.bridge }}</option></select></div>
            <div class="field"><label>{{ t('Modèle de carte') }}</label>
              <select class="select" v-model="n.model"><option value="virtio">VirtIO ({{ t('rapide') }})</option><option value="e1000e">Intel e1000e</option><option value="e1000">Intel e1000</option><option value="rtl8139">Realtek 8139</option></select></div>
            <div class="field"><label>{{ t('Adresse MAC') }}</label><div class="row"><input class="input mono" v-model.trim="n.mac" :placeholder="t('automatique')" /><button class="btn sm icon" :title="t('Nouvelle MAC')" @click="n.mac = randomMac()"><Shuffle :size="13" /></button></div></div>
            <div class="field"><label>{{ t('Ordre de démarrage (PXE)') }}</label><input class="input" type="number" min="0" :value="n.boot_order || ''" @input="(e) => (n.boot_order = +e.target.value || null)" /></div>
            <label class="check"><input type="checkbox" v-model="n.connected" />{{ t('Câble branché') }}</label>
          </div>
        </div>
        <div class="notice info small"><Info :size="16" />{{ t('Les adresses IP des VM se changent ensuite depuis la fiche de la VM (onglet « Réseau & IP »).') }}</div>
      </template>

      <!-- USB -->
      <template v-if="sec === 'usb'">
        <h3>{{ t('Périphériques USB') }}</h3>
        <div class="notice info small">{{ t('Cochez les périphériques à passer à la VM (clé Zigbee, imprimante, dongle…). Ils seront reconnectés automatiquement.') }}</div>
        <label v-for="u in hostUsb" :key="u.vendor + u.product" class="card check usb">
          <input type="checkbox" :checked="hasUsb(u)" @change="toggleUsb(u)" />
          <Usb :size="16" /><span>{{ u.label || t('Périphérique') }}</span><span class="mono tiny muted right">{{ u.vendor }}:{{ u.product }}</span>
        </label>
        <div v-if="!hostUsb.length" class="muted small">{{ t('Aucun périphérique USB détecté') }}</div>
      </template>

      <!-- PCI -->
      <template v-if="sec === 'pci'">
        <h3>{{ t('PCI / GPU passthrough') }}</h3>
        <div v-if="caps && !caps.iommu" class="notice warn small"><AlertTriangle :size="16" />{{ t("IOMMU inactif : activez VT-d / AMD-Vi dans le BIOS. nasbyoni ajoute déjà intel_iommu=on / amd_iommu=on au démarrage.") }}</div>
        <div class="notice info small">{{ t('Passez une carte graphique, une carte réseau ou un contrôleur SATA directement à la VM. Pour un GPU, cochez aussi sa partie audio (même groupe IOMMU).') }}</div>
        <input class="input" v-model="pciFilter" :placeholder="t('Filtrer (ex. VGA, NVIDIA, Ethernet)')" />
        <div class="table-wrap" style="max-height: 420px">
          <table class="table small">
            <thead><tr><th></th><th>{{ t('Adresse') }}</th><th>{{ t('Périphérique') }}</th><th>IOMMU</th><th>{{ t('Pilote') }}</th></tr></thead>
            <tbody>
              <tr v-for="p in pciList" :key="p.address" :class="{ selected: hasPci(p) }">
                <td><input type="checkbox" :checked="hasPci(p)" @change="togglePci(p)" /></td>
                <td class="mono">{{ p.address }}</td>
                <td>{{ p.label }} <span v-if="p.gpu" class="badge accent">GPU</span></td>
                <td>{{ p.iommu_group ?? '—' }}</td>
                <td class="mono tiny">{{ p.driver || '—' }}</td>
              </tr>
            </tbody>
          </table>
        </div>
      </template>

      <!-- DÉMARRAGE -->
      <template v-if="sec === 'boot'">
        <h3>{{ t('Démarrage') }}</h3>
        <div class="notice info small">{{ t('Si aucun ordre n’est défini sur les disques / CD / cartes réseau, cet ordre simple est utilisé.') }}</div>
        <div class="col">
          <div v-for="(b, i) in c.boot" :key="b" class="card row bootitem">
            <span class="badge">{{ i + 1 }}</span><b>{{ bootLabel(b) }}</b><div class="grow"></div>
            <button class="btn sm icon" :disabled="i === 0" @click="moveBoot(i, -1)"><ArrowUp :size="13" /></button>
            <button class="btn sm icon" :disabled="i === c.boot.length - 1" @click="moveBoot(i, 1)"><ArrowDown :size="13" /></button>
            <button class="btn sm icon" @click="c.boot.splice(i, 1)"><X :size="13" /></button>
          </div>
          <div class="row"><button v-for="b in ['cdrom', 'hd', 'network']" :key="b" class="btn sm" :disabled="c.boot.includes(b)" @click="c.boot.push(b)"><Plus :size="13" />{{ bootLabel(b) }}</button></div>
          <label class="check"><input type="checkbox" v-model="c.boot_menu" />{{ t('Afficher le menu de démarrage (touche Échap / F12)') }}</label>
        </div>
      </template>

      <div v-if="error" class="notice danger small">{{ error }}</div>
    </section>
  </div>
  <div v-else class="empty"><div class="spinner"></div></div>
</template>

<script setup>
import { computed, onMounted, ref } from 'vue'
import {
  Settings2, Cpu, MemoryStick, Monitor, HardDrive, Network, Usb, CircuitBoard, ListOrdered, Save, Plus, Trash2,
  Disc3, Shuffle, Info, AlertTriangle, ArrowUp, ArrowDown, X, Expand,
} from 'lucide-vue-next'
import { api, bytes } from '../api'
import { closeWindow, toast, toastError } from '../store'
import { t } from '../i18n'

const props = defineProps({ name: String, onSaved: Function, win: Object })
const isNew = !props.name
const c = ref(null)
const orig = ref(null)
const sec = ref('general')
const busy = ref(false)
const error = ref('')
const isos = ref([])
const nets = ref([])
const hostUsb = ref([])
const hostPci = ref([])
const hostDisks = ref([])
const caps = ref(null)
const info = ref(null)
const preset = ref('linux')
const pciFilter = ref('')

const sections = [
  { id: 'general', label: 'Général', icon: Settings2 },
  { id: 'system', label: 'Système', icon: MemoryStick },
  { id: 'cpu', label: 'Processeur', icon: Cpu },
  { id: 'display', label: 'Affichage', icon: Monitor },
  { id: 'storage', label: 'Stockage', icon: HardDrive },
  { id: 'network', label: 'Réseau', icon: Network },
  { id: 'usb', label: 'USB', icon: Usb },
  { id: 'pci', label: 'PCI / GPU', icon: CircuitBoard },
  { id: 'boot', label: 'Démarrage', icon: ListOrdered },
]
const presets = [
  { id: 'win11', label: 'Windows 11', hint: 'UEFI + Secure Boot + TPM, 8 Go, 4 cœurs, 80 Go', cfg: { os_type: 'windows', memory_mb: 8192, cores: 4, firmware: 'uefi', secure_boot: true, tpm: true, video: 'qxl', clock: 'localtime', hyperv: true, disks: [{ size_gb: 80, bus: 'sata' }], cdroms: [{ bus: 'sata', boot_order: 1 }, { bus: 'sata' }], nics: [{ mode: 'bridged', model: 'e1000e' }], sound: 'ich9' } },
  { id: 'win10', label: 'Windows 10', hint: 'UEFI, 4 Go, 2 cœurs, 64 Go', cfg: { os_type: 'windows', memory_mb: 4096, cores: 2, firmware: 'uefi', secure_boot: false, tpm: false, video: 'qxl', clock: 'localtime', hyperv: true, disks: [{ size_gb: 64, bus: 'sata' }], cdroms: [{ bus: 'sata', boot_order: 1 }, { bus: 'sata' }], nics: [{ mode: 'bridged', model: 'e1000e' }], sound: 'ich9' } },
  { id: 'linux', label: 'Linux (Ubuntu, Debian…)', hint: 'UEFI, VirtIO, 2 Go, 2 cœurs, 32 Go', cfg: { os_type: 'linux', memory_mb: 2048, cores: 2, firmware: 'uefi', secure_boot: false, tpm: false, video: 'virtio', clock: 'utc', disks: [{ size_gb: 32, bus: 'virtio' }], cdroms: [{ bus: 'sata', boot_order: 1 }], nics: [{ mode: 'nat', model: 'virtio' }] } },
  { id: 'server', label: t('Serveur sans écran'), hint: 'BIOS, 1 Go, réseau en pont', cfg: { os_type: 'linux', memory_mb: 1024, cores: 1, firmware: 'bios', video: 'virtio', disks: [{ size_gb: 16, bus: 'virtio' }], cdroms: [{ bus: 'sata', boot_order: 1 }], nics: [{ mode: 'bridged', model: 'virtio' }] } },
  { id: 'router', label: 'pfSense / OPNsense', hint: '2 cartes réseau, BIOS, 2 Go', cfg: { os_type: 'other', memory_mb: 2048, cores: 2, firmware: 'bios', video: 'vga', disks: [{ size_gb: 16, bus: 'virtio' }], cdroms: [{ bus: 'sata', boot_order: 1 }], nics: [{ mode: 'bridged', model: 'virtio' }, { mode: 'hostonly', model: 'virtio' }] } },
]
const base = () => ({
  name: '', description: '', os_type: 'linux', memory_mb: 2048, sockets: 1, cores: 2, threads: 1, cpu_mode: 'host-passthrough',
  machine: 'q35', firmware: 'uefi', secure_boot: false, tpm: false, disks: [], cdroms: [], nics: [], display: 'vnc', video: 'virtio',
  vram_mb: 16, sound: '', usb: [], pci: [], autostart: false, clock: 'utc', boot_menu: true, hyperv: false, balloon: true,
  nested_virt: false, hugepages: false, boot: ['cdrom', 'hd'], uuid: '',
  on_crash: 'restart', watchdog: false, keep_running: false, autostart_order: 0, autostart_delay: 0,
})
const diskDefaults = (d) => ({ path: '', size_gb: 32, format: 'qcow2', bus: 'virtio', cache: 'writeback', boot_order: null, discard: true, passthrough: false, ...d })
const netFor = (m) => ({ nat: 'default', hostonly: 'hostonly', internal: 'intnet' })[m] || ''
const nicDefaults = (n) => { const x = { mode: 'nat', network: '', bridge: 'br0', model: 'virtio', mac: '', connected: true, boot_order: null, ...n }; if (!x.network) x.network = netFor(x.mode); return x }
function applyPreset(p) {
  preset.value = p.id
  const name = c.value.name
  const x = { ...base(), ...p.cfg }
  x.disks = (p.cfg.disks || []).map(diskDefaults)
  x.cdroms = (p.cfg.cdroms || []).map((cd) => ({ iso: null, bus: 'sata', boot_order: null, ...cd }))
  x.nics = (p.cfg.nics || []).map(nicDefaults)
  x.name = name
  if (x.disks[0]) x.disks[0].boot_order = 2
  c.value = x
}
const vcpus = computed(() => (c.value.sockets || 1) * (c.value.cores || 1) * (c.value.threads || 1))
const maxMem = computed(() => Math.max(4096, Math.floor((info.value?.mem_total || 8 * 1073741824) / 1048576)))
const origPath = (d) => orig.value?.disks?.find((x) => x.path && x.path === d.path)
async function resizeDisk(i, d) {
  if (!confirm(t('Agrandir le disque {n} à {g} Go ? Une réduction ne sera plus possible ensuite.', { n: i + 1, g: d.newSize }))) return
  try {
    const idx = orig.value.disks.indexOf(origPath(d))
    const r = await api.post(`/vms/${props.name}/disks/${idx}/resize`, { size_gb: d.newSize })
    d.size_gb = d.newSize; const o = origPath(d); if (o) o.size_gb = d.newSize; d.newSize = null
    toast(r.message, 'success', 12000)
  } catch (e) { toastError(e) }
}
const addDisk = () => c.value.disks.push(diskDefaults({ bus: c.value.os_type === 'windows' ? 'sata' : 'virtio' }))
const fixNic = (n) => { n.network = netFor(n.mode) }
const randomMac = () => '52:54:00:' + [0, 0, 0].map(() => Math.floor(Math.random() * 256).toString(16).padStart(2, '0')).join(':')
const hasUsb = (u) => c.value.usb.some((x) => x.vendor === u.vendor && x.product === u.product)
const toggleUsb = (u) => { const i = c.value.usb.findIndex((x) => x.vendor === u.vendor && x.product === u.product); i >= 0 ? c.value.usb.splice(i, 1) : c.value.usb.push({ ...u }) }
const hasPci = (p) => c.value.pci.some((x) => x.address === p.address)
const togglePci = (p) => { const i = c.value.pci.findIndex((x) => x.address === p.address); i >= 0 ? c.value.pci.splice(i, 1) : c.value.pci.push({ address: p.address, label: p.label, rom_bar: false }) }
const pciList = computed(() => hostPci.value.filter((p) => !pciFilter.value || (p.label + p.address).toLowerCase().includes(pciFilter.value.toLowerCase())))
const bootLabel = (b) => ({ cdrom: t('Lecteur CD'), hd: t('Disque dur'), network: t('Réseau (PXE)') })[b]
function moveBoot(i, d) { const b = c.value.boot; [b[i], b[i + d]] = [b[i + d], b[i]] }

async function save() {
  error.value = ''
  if (!c.value.name) return (error.value = t('Donnez un nom à la VM'))
  busy.value = true
  try {
    // création des réseaux virtuels par défaut si besoin
    for (const n of c.value.nics) {
      if (n.mode === 'hostonly' && n.network === 'hostonly' && !nets.value.find((x) => x.name === 'hostonly'))
        await api.post('/vms/networks', { name: 'hostonly', mode: 'hostonly', address: '192.168.56.1', prefix: 24, dhcp: true }).catch(() => {})
      if (n.mode === 'internal' && n.network === 'intnet' && !nets.value.find((x) => x.name === 'intnet'))
        await api.post('/vms/networks', { name: 'intnet', mode: 'internal' }).catch(() => {})
    }
    if (isNew) await api.post('/vms', c.value)
    else {
      const r = await api.put('/vms/' + props.name, c.value)
      if (r.applied_on_next_boot) toast(t('Modifications enregistrées : elles s’appliqueront au prochain démarrage de la VM'), 'info', 7000)
    }
    toast(isNew ? t('VM créée') : t('VM enregistrée'), 'success')
    props.onSaved && props.onSaved()
    if (props.win) closeWindow(props.win)
  } catch (e) { error.value = e.message } finally { busy.value = false }
}

onMounted(async () => {
  const [i, n, u, p, ca, inf, dk] = await Promise.all([
    api.get('/isos').catch(() => []), api.get('/vms/networks').catch(() => []), api.get('/vms/host/usb').catch(() => []),
    api.get('/vms/host/pci').catch(() => []), api.get('/vms/host/caps').catch(() => null), api.get('/system/info').catch(() => null),
    api.get('/storage/disks').catch(() => []),
  ])
  isos.value = i; nets.value = n; hostUsb.value = u; hostPci.value = p; caps.value = ca; info.value = inf
  hostDisks.value = dk.filter((d) => !d.system && !d.pool)
  if (isNew) {
    c.value = base()
    applyPreset(presets[2])
  } else {
    const d = await api.get('/vms/' + props.name)
    const x = { ...base(), ...(d.config || { name: props.name }) }
    x.disks = x.disks.map(diskDefaults)
    x.nics = x.nics.map(nicDefaults)
    c.value = x
    orig.value = JSON.parse(JSON.stringify(x))
  }
})
</script>

<style scoped>
.app-side .grow { flex: 1; }
.presets { display: grid; grid-template-columns: repeat(auto-fill, minmax(190px, 1fr)); gap: 8px; }
.preset { display: flex; flex-direction: column; gap: 4px; text-align: left; font: inherit; color: inherit; padding: 12px; }
.preset.sel { border-color: var(--accent); background: color-mix(in srgb, var(--accent) 14%, transparent); }
.dev { display: flex; flex-direction: column; gap: 12px; padding: 14px; }
.dev b { display: inline-flex; gap: 6px; align-items: center; }
.usb { padding: 10px 12px; }
.bootitem { padding: 8px 12px; }
input[type='range'] { accent-color: var(--accent); }
</style>

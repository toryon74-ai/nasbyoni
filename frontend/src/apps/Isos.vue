<template>
  <div class="app-main" @dragover.prevent @drop.prevent="(e) => doUpload([...e.dataTransfer.files])">
    <div class="toolbar">
      <h2>{{ t('ISO et images disque') }}</h2><div class="grow"></div>
      <button class="btn sm" @click="openCreate"><PlusCircle :size="14" />{{ t('Créer une image') }}</button>
      <button class="btn sm" @click="load"><RefreshCw :size="14" /></button>
      <button class="btn sm primary" @click="fileInput.click()"><Upload :size="14" />{{ t('Envoyer depuis mon PC') }}</button>
      <input ref="fileInput" type="file" accept=".iso,.img,.qcow2,.vdi,.vmdk,.vhd,.vhdx,.ova,.raw" multiple hidden @change="(e) => doUpload([...e.target.files])" />
    </div>
    <div class="card col">
      <b>{{ t('Télécharger depuis Internet') }}</b>
      <div class="row wrap">
        <input class="input mono" v-model.trim="url" placeholder="https://cdimage.debian.org/…/debian-13-amd64-netinst.iso" style="flex: 3; min-width: 260px" />
        <input class="input" v-model.trim="name" :placeholder="t('nom du fichier (optionnel)')" style="flex: 1; min-width: 160px" />
        <button class="btn primary" :disabled="!url" @click="download"><Download :size="14" />{{ t('Télécharger') }}</button>
      </div>
      <div class="sugg">
        <template v-for="s in suggestions" :key="s.name">
          <button v-if="s.url" class="chip" @click="url = s.url"><Sparkles :size="12" />{{ s.name }}</button>
          <a v-else class="chip" :href="s.page" target="_blank" rel="noopener"><ExternalLink :size="12" />{{ s.name }}</a>
        </template>
      </div>
    </div>
    <div v-if="img.mounts.length" class="card col">
      <b>{{ t('Images montées') }}</b>
      <div v-for="m in img.mounts" :key="m.name" class="row wrap mrow">
        <FolderOpen :size="16" /><b>{{ m.name }}</b>
        <span class="mono tiny muted grow">{{ m.file }}</span>
        <span class="badge" :class="m.rw ? 'warn' : ''">{{ m.rw ? t('lecture / écriture') : t('lecture seule') }}</span>
        <span class="tiny faint">{{ t('{n} partition(s)', { n: m.partitions }) }}</span>
        <button class="btn sm" @click="openFiles(m.path)"><FolderOpen :size="14" />{{ t('Ouvrir') }}</button>
        <button class="btn sm" @click="unmountImg(m)"><CircleOff :size="14" />{{ t('Démonter') }}</button>
      </div>
    </div>
    <div v-if="uploading" class="card col small"><span>{{ t('Envoi en cours…') }} {{ Math.round(uploading) }} %</span><div class="progress"><div :style="{ width: uploading + '%' }"></div></div></div>
    <div v-if="!isos.length" class="empty"><Disc3 :size="44" />{{ t('Aucune image. Glissez une ISO ici ou téléchargez-en une.') }}</div>
    <div class="table-wrap" v-else>
      <table class="table">
        <thead><tr><th>{{ t('Fichier') }}</th><th>{{ t('Type') }}</th><th>{{ t('Taille') }}</th><th>{{ t('Date') }}</th><th></th></tr></thead>
        <tbody>
          <tr v-for="i in isos" :key="i.path">
            <td><div class="row"><Disc3 :size="17" /><b>{{ i.name }}</b></div><div class="mono tiny faint">{{ i.path }}</div></td>
            <td><span class="badge">{{ i.ext.toUpperCase() }}</span></td>
            <td>{{ bytes(i.size) }}</td>
            <td class="muted small">{{ date(i.mtime) }}</td>
            <td class="actions">
              <button v-if="mountable(i) && !isMounted(i)" class="btn sm" @click="mountImg(i)"><HardDriveDownload :size="14" />{{ t('Monter') }}</button>
              <button v-if="isMounted(i)" class="btn sm" @click="openFiles(isMounted(i).path)"><FolderOpen :size="14" />{{ t('Ouvrir') }}</button>
              <button v-if="mountable(i)" class="btn sm icon" :title="t('Convertir')" @click="conv = { i, format: i.ext === 'qcow2' ? 'vmdk' : 'qcow2' }"><Shuffle :size="14" /></button>
              <button v-if="mountable(i)" class="btn sm icon" :title="t('Écrire sur un disque / une clé USB')" @click="wr = { i, device: '', confirm: '' }"><Usb :size="14" /></button>
              <button class="btn sm icon" :title="t('Copier le chemin')" @click="copy(i.path)"><Copy :size="14" /></button>
              <button class="btn sm danger icon" @click="remove(i)"><Trash2 :size="14" /></button>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <Modal v-if="mnt" :title="t('Monter {n}', { n: mnt.i.name })" @close="mnt = null">
      <div class="tiny muted">{{ t('Le contenu apparaît dans Fichiers (dossier « {d} »), une partition par sous-dossier.', { d: 'Images' }) }}</div>
      <label class="check"><input type="radio" :value="false" v-model="mnt.rw" />{{ t('Lecture seule (conseillé)') }}</label>
      <label class="check" :class="{ dis: mnt.i.ext === 'iso' }"><input type="radio" :value="true" v-model="mnt.rw" :disabled="mnt.i.ext === 'iso'" />{{ t('Lecture et écriture (modifier les fichiers de l’image)') }}</label>
      <div v-if="mnt.rw" class="notice warn small"><AlertTriangle :size="16" />{{ t('N’utilisez pas cette image dans une VM tant qu’elle est montée en écriture.') }}</div>
      <template #footer><button class="btn" @click="mnt = null">{{ t('Annuler') }}</button><button class="btn primary" :disabled="busy" @click="doMount"><span v-if="busy" class="spinner"></span>{{ t('Monter') }}</button></template>
    </Modal>

    <Modal v-if="conv" :title="t('Convertir {n}', { n: conv.i.name })" @close="conv = null">
      <div class="field"><label>{{ t('Nouveau format') }}</label>
        <select class="select" v-model="conv.format">
          <option value="qcow2">qcow2 (KVM / Proxmox / nasbyoni)</option><option value="img">img / raw ({{ t('image brute') }})</option>
          <option value="vmdk">vmdk (VMware)</option><option value="vdi">vdi (VirtualBox)</option><option value="vhdx">vhdx (Hyper-V)</option><option value="vhd">vhd (Hyper-V / Azure)</option>
        </select></div>
      <div class="tiny muted">{{ t('Le fichier d’origine est conservé.') }}</div>
      <template #footer><button class="btn" @click="conv = null">{{ t('Annuler') }}</button><button class="btn primary" @click="doConvert">{{ t('Convertir') }}</button></template>
    </Modal>

    <Modal v-if="wr" :title="t('Écrire {n} sur un disque', { n: wr.i.name })" @close="wr = null">
      <div class="field"><label>{{ t('Disque ou clé USB') }}</label>
        <select class="select" v-model="wr.device"><option value="" disabled>{{ t('Choisir…') }}</option>
          <option v-for="d in img.disks.filter((x) => !x.system && !x.pool)" :key="d.path" :value="d.path">{{ d.model }} — {{ d.path }} ({{ bytes(d.size) }}){{ d.removable ? ' · USB' : '' }}</option></select></div>
      <div class="notice danger small"><AlertTriangle :size="16" />{{ t('Tout le contenu du disque choisi sera définitivement effacé.') }}</div>
      <div v-if="wr.device" class="field"><label>{{ t('Tapez « {n} » pour confirmer', { n: wr.device.replace('/dev/', '') }) }}</label><input class="input mono" v-model.trim="wr.confirm" /></div>
      <template #footer><button class="btn" @click="wr = null">{{ t('Annuler') }}</button><button class="btn danger" :disabled="!wr.device || wr.confirm !== wr.device.replace('/dev/', '')" @click="doWrite">{{ t('Écrire') }}</button></template>
    </Modal>

    <Modal v-if="cr" :title="t('Créer une image')" width="min(600px,96vw)" @close="cr = null">
      <div class="row wrap" style="gap: 6px">
        <button class="btn sm" :class="{ primary: cr.mode === 'disk' }" @click="cr.mode = 'disk'; cr.name = 'disque.img'"><HardDrive :size="14" />{{ t('Copie d’un disque') }}</button>
        <button class="btn sm" :class="{ primary: cr.mode === 'folder' }" @click="cr.mode = 'folder'; cr.name = 'dossier.iso'"><FolderOpen :size="14" />{{ t('ISO d’un dossier') }}</button>
        <button class="btn sm" :class="{ primary: cr.mode === 'empty' }" @click="cr.mode = 'empty'; cr.name = 'nouveau.qcow2'"><File :size="14" />{{ t('Image vide') }}</button>
      </div>
      <div class="form cols-2">
        <div v-if="cr.mode === 'disk'" class="field span-2"><label>{{ t('Disque à copier') }}</label>
          <select class="select" v-model="cr.source"><option v-for="d in img.disks.filter((x) => !x.system)" :key="d.path" :value="d.path">{{ d.model }} — {{ d.path }} ({{ bytes(d.size) }}){{ d.pool ? ' · ' + t('volume {p}', { p: d.pool }) : '' }}</option></select>
          <span class="tiny faint">{{ t('Copie complète, secteur par secteur (sauvegarde d’un disque, d’une carte SD, d’une clé USB…). Le format .qcow2 ne prend que la place réellement utilisée.') }}</span></div>
        <div v-if="cr.mode === 'folder'" class="field span-2"><label>{{ t('Dossier') }}</label><input class="input mono" v-model.trim="cr.source" placeholder="/DATA/Documents/projet" /></div>
        <div v-if="cr.mode === 'empty'" class="field"><label>{{ t('Taille (Go)') }}</label><input class="input" type="number" min="1" v-model.number="cr.size_gb" /></div>
        <div class="field" :class="{ 'span-2': cr.mode !== 'empty' }"><label>{{ t('Nom du fichier') }}</label><input class="input mono" v-model.trim="cr.name" />
          <span class="tiny faint">{{ cr.mode === 'folder' ? '.iso' : '.img · .qcow2 · .vmdk · .vdi · .vhd · .vhdx' }}</span></div>
      </div>
      <div v-if="cr.mode === 'disk' && img.disks.find((x) => x.path === cr.source && x.pool)" class="notice warn small"><AlertTriangle :size="16" />{{ t('Ce disque est utilisé par un volume : la copie peut être incohérente si des fichiers changent pendant ce temps.') }}</div>
      <template #footer><button class="btn" @click="cr = null">{{ t('Annuler') }}</button><button class="btn primary" :disabled="!cr.name || (cr.mode !== 'empty' && !cr.source)" @click="doCreate">{{ t('Créer') }}</button></template>
    </Modal>

    <div class="notice info small"><Info :size="16" />{{ t('Les ISO sont rangées dans /DATA/ISOs et apparaissent dans les lecteurs CD des machines virtuelles. Les images .ova/.vdi/.vmdk/.vhd peuvent être importées depuis l’application Machines virtuelles.') }}</div>
  </div>
</template>

<script setup>
import { onMounted, onUnmounted, ref } from 'vue'
import { RefreshCw, Upload, Download, Sparkles, ExternalLink, Disc3, Copy, Trash2, Info, PlusCircle, FolderOpen, Shuffle, Usb, HardDrive, File, AlertTriangle, HardDriveDownload, CircleOff } from 'lucide-vue-next'
import Modal from '../components/Modal.vue'
import { openApp } from '../store'
import { appById } from '../apps'
import { api, bytes, date, upload } from '../api'
import { toast, toastError, pollJobsSoon } from '../store'
import { t } from '../i18n'

const isos = ref([])
const suggestions = ref([])
const url = ref('')
const name = ref('')
const uploading = ref(0)
const fileInput = ref(null)
const img = ref({ mounts: [], disks: [] })
const mnt = ref(null)
const conv = ref(null)
const wr = ref(null)
const cr = ref(null)
const busy = ref(false)
async function load() {
  try { isos.value = await api.get('/isos') } catch (e) { toastError(e) }
  try { img.value = await api.get('/images') } catch { /* */ }
}
const mountable = (i) => ['iso', 'img', 'raw', 'qcow2', 'vmdk', 'vdi', 'vhd', 'vhdx'].includes(i.ext)
const isMounted = (i) => img.value.mounts.find((m) => m.file === i.path)
function mountImg(i) { mnt.value = { i, rw: false } }
async function doMount() {
  busy.value = true
  try { const r = await api.post('/images/mount', { path: mnt.value.i.path, rw: mnt.value.rw }); toast(t('Image montée ({n} partition(s))', { n: r.partitions }), 'success'); mnt.value = null; await load(); openFiles(r.path) } catch (e) { toastError(e) } finally { busy.value = false }
}
async function unmountImg(m) { try { await api.post('/images/unmount', { name: m.name }); toast(t('Image démontée'), 'success'); load() } catch (e) { toastError(e) } }
function openFiles(path) { openApp(appById('files'), { key: 'files:' + path, path }) }
async function doConvert() { try { await api.post('/images/convert', { path: conv.value.i.path, format: conv.value.format }); toast(t('Conversion lancée'), 'success'); pollJobsSoon(); conv.value = null } catch (e) { toastError(e) } }
async function doWrite() { try { await api.post('/images/write', { path: wr.value.i.path, device: wr.value.device, confirm: wr.value.confirm }); toast(t('Écriture lancée'), 'success'); pollJobsSoon(); wr.value = null } catch (e) { toastError(e) } }
function openCreate() { cr.value = { mode: 'disk', source: '', name: 'disque.img', size_gb: 32 } }
async function doCreate() { try { await api.post('/images/create', cr.value); toast(t('Création lancée'), 'success'); pollJobsSoon(); cr.value = null } catch (e) { toastError(e) } }
async function download() {
  try { await api.post('/isos/download', { url: url.value, name: name.value }); toast(t('Téléchargement lancé'), 'success'); pollJobsSoon(); url.value = ''; name.value = '' } catch (e) { toastError(e) }
}
async function doUpload(files) {
  if (!files.length) return
  uploading.value = 0.1
  try { await upload('/isos/upload', files, (p) => (uploading.value = Math.max(0.1, p))); toast(t('Envoi terminé'), 'success'); load() } catch (e) { toastError(e) } finally { uploading.value = 0 }
}
async function remove(i) { if (confirm(t('Supprimer {n} ?', { n: i.name }))) try { await api.del('/isos/' + encodeURIComponent(i.name)); load() } catch (e) { toastError(e) } }
function copy(p) { navigator.clipboard?.writeText(p); toast(t('Chemin copié')) }
const onJob = (e) => { if (e.detail.kind === 'iso') load() }
onMounted(() => { load(); api.get('/isos/suggestions').then((s) => (suggestions.value = s)); window.addEventListener('nb-job-done', onJob) })
onUnmounted(() => window.removeEventListener('nb-job-done', onJob))
</script>

<style scoped>
.app-main { height: 100%; }
.mrow { padding: 8px 10px; border-radius: 10px; background: var(--panel); gap: 8px; }
.dis { opacity: 0.5; }
.sugg { display: flex; flex-wrap: wrap; gap: 6px; }
.chip { display: inline-flex; align-items: center; gap: 5px; height: 28px; padding: 0 11px; border-radius: 20px; border: 1px solid var(--border); background: var(--panel); color: var(--muted); cursor: pointer; font: inherit; font-size: 12px; }
.chip:hover { color: var(--text); text-decoration: none; border-color: var(--border-strong); }
</style>

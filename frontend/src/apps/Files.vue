<template>
  <div class="app" @dragover.prevent="drag = true" @dragleave.self="drag = false" @drop.prevent="onDrop">
    <nav class="app-side">
      <h4 style="padding: 4px 10px">{{ t('Emplacements') }}</h4>
      <button v-for="r in roots.filter((x) => x.kind !== 'remote')" :key="r.path" class="nav" :class="{ active: mode === 'files' && cwd.startsWith(r.path) }" @click="go(r.path)">
        <component :is="r.kind === 'cloud' ? Cloud : r.kind === 'pool' ? HardDrive : r.kind === 'share' ? FolderOpen : r.kind === 'image' ? Disc3 : Home" :size="16" /><span class="ellipsis">{{ r.name }}</span>
      </button>
      <div class="sep"></div>
      <h4 style="padding: 4px 10px">{{ t('Outils') }}</h4>
      <button class="nav" :class="{ active: mode === 'trash' }" @click="mode = 'trash'"><Trash2 :size="16" />{{ t('Corbeille') }}</button>
      <button class="nav" :class="{ active: mode === 'usage' }" @click="mode = 'usage'"><PieChart :size="16" />{{ t('Analyseur d’espace') }}</button>
      <button class="nav" :class="{ active: mode === 'links' }" @click="mode = 'links'"><Link2 :size="16" />{{ t('Liens publics') }}</button>
      <template v-if="store.user.role === 'admin'">
      <div class="sep"></div>
      <div class="row between" style="padding: 4px 10px"><h4>{{ t('Réseau') }}</h4><button class="btn ghost icon sm" :title="t('Connecter un NAS')" @click="remDlg = {}"><Plus :size="15" /></button></div>
      <div v-for="r in remotes" :key="r.remote.name" class="nav remote" :class="{ active: cwd.startsWith(r.path) }" @click="r.mounted ? go(r.path) : mountRemote(r)">
        <Server :size="16" :style="{ color: r.mounted ? 'var(--ok, #4ade80)' : 'var(--faint)' }" /><span class="ellipsis grow">{{ r.remote.name }}</span>
        <button class="btn ghost icon xs" :title="t('Options')" @click.stop="remMenu = remMenu === r.remote.name ? null : r.remote.name"><MoreHorizontal :size="14" /></button>
        <div v-if="remMenu === r.remote.name" class="rmenu card" @click.stop>
          <div class="tiny muted mono">{{ r.remote.kind === 'smb' ? '//' + r.remote.host + '/' + r.remote.share : r.remote.host + ':' + r.remote.share }}</div>
          <div v-if="r.mounted && r.size" class="tiny">{{ bytes(r.size - r.used) }} {{ t('libres sur') }} {{ bytes(r.size) }}</div>
          <button class="btn sm" @click="r.mounted ? unmountRemote(r) : mountRemote(r)">{{ r.mounted ? t('Déconnecter') : t('Connecter') }}</button>
          <button class="btn sm" @click="remDlg = { ...r.remote }; remMenu = null">{{ t('Modifier') }}</button>
          <button class="btn sm danger" @click="removeRemote(r)">{{ t('Supprimer') }}</button>
        </div>
      </div>
      <button v-if="!remotes.length" class="nav faint" @click="remDlg = {}"><Plus :size="16" />{{ t('Connecter un NAS…') }}</button>
      <div class="sep"></div>
      <h4 style="padding: 4px 10px">{{ t('Raccourcis') }}</h4>
      <button v-for="s in shortcuts" :key="s.p" class="nav" @click="go(s.p)"><component :is="s.i" :size="16" />{{ t(s.n) }}</button>
      </template>
    </nav>
    <section v-if="mode === 'trash'" class="app-main"><TrashView @restored="load" /></section>
    <section v-else-if="mode === 'usage'" class="app-main"><SpaceAnalyzer :path="cwd" :key="cwd" /></section>
    <section v-else-if="mode === 'links'" class="app-main"><LinksView /></section>
    <section v-else-if="mode === 'search'" class="app-main col" style="gap: 10px">
      <div class="row between wrap">
        <div><h3 style="margin: 0">{{ t('Résultats pour « {q} »', { q: lastQ }) }}</h3>
          <div class="tiny muted mono">{{ searchIn || t('tous vos emplacements') }}</div></div>
        <div class="row">
          <form class="fsearch" @submit.prevent="doSearch(false)"><Search :size="14" /><input v-model="sq" /></form>
          <button class="btn sm" @click="mode = 'files'">{{ t('Fermer') }}</button>
        </div>
      </div>
      <div v-if="searching" class="row"><span class="spinner"></span>{{ t('Recherche…') }}</div>
      <div v-else-if="!results.length" class="empty"><SearchX :size="40" />{{ t('Aucun fichier ne correspond.') }}</div>
      <div v-else class="col" style="gap: 2px">
        <div class="tiny faint">{{ t('{n} résultat(s)', { n: results.length }) }}<span v-if="resTrunc"> · {{ t('affinez la recherche pour en voir plus') }}</span></div>
        <button v-for="r in results" :key="r.path" class="srow" @click="openResult(r)">
          <component :is="r.dir ? Folder : File" :size="17" :style="{ color: r.dir ? 'var(--accent)' : 'var(--faint)' }" />
          <span class="col" style="min-width: 0; gap: 0; align-items: flex-start">
            <span class="ellipsis">{{ r.name }}</span>
            <span class="tiny faint ellipsis mono">{{ r.path.slice(0, r.path.length - r.name.length - 1) }}</span>
          </span>
          <span class="grow"></span>
          <span class="tiny faint">{{ r.dir ? '' : bytes(r.size) }}</span>
        </button>
      </div>
    </section>
    <section v-else class="app-main fm">
      <div class="toolbar">
        <button class="btn sm icon" :disabled="!parent" @click="go(parent)"><ArrowUp :size="15" /></button>
        <button class="btn sm icon" @click="load"><RefreshCw :size="14" /></button>
        <div class="crumbs">
          <button v-for="(c, i) in crumbs" :key="i" class="crumb" @click="go(c.path)">{{ c.name }}</button>
        </div>
        <div class="grow"></div>
        <form class="fsearch" @submit.prevent="doSearch(true)">
          <Search :size="14" /><input v-model="sq" :placeholder="t('Rechercher dans ce dossier…')" @keydown.esc="sq = ''" />
        </form>
        <button class="btn sm icon" :title="t('Analyser l’espace de ce dossier')" @click="mode = 'usage'"><PieChart :size="14" /></button>
        <button class="btn sm" @click="mkdir"><FolderPlus :size="14" />{{ t('Dossier') }}</button>
        <button class="btn sm primary" @click="fileInput.click()"><Upload :size="14" />{{ t('Envoyer') }}</button>
        <input ref="fileInput" type="file" multiple hidden @change="(e) => doUpload([...e.target.files])" />
        <button class="btn sm icon" :title="t('Fichiers cachés')" :class="{ primary: hidden }" @click="hidden = !hidden; load()"><Eye :size="14" /></button>
        <button class="btn sm icon" @click="grid = !grid"><component :is="grid ? List : LayoutGrid" :size="14" /></button>
      </div>

      <div v-if="selection.length || clip" class="toolbar selbar">
        <span class="small muted">{{ t('{n} sélectionné(s)', { n: selection.length }) }}</span>
        <button v-if="selection.length === 1 && !selected[0].is_dir && kindOf(selected[0].ext)" class="btn sm" @click="preview(selected[0])"><Eye :size="14" />{{ t('Aperçu') }}</button>
        <button v-if="selection.length === 1 && !selected[0].is_dir" class="btn sm" @click="download(selected[0])"><Download :size="14" />{{ t('Télécharger') }}</button>
        <button v-if="selection.length === 1" class="btn sm" @click="rename(selected[0])"><PencilLine :size="14" />{{ t('Renommer') }}</button>
        <button v-if="selection.length === 1 && store.user.role !== 'readonly'" class="btn sm" @click="linkFor = selected[0].path"><Link2 :size="14" />{{ t('Lien public') }}</button>
        <button v-if="selection.length" class="btn sm" @click="setClip(false)"><Copy :size="14" />{{ t('Copier') }}</button>
        <button v-if="selection.length" class="btn sm" @click="setClip(true)"><Scissors :size="14" />{{ t('Couper') }}</button>
        <button v-if="clip" class="btn sm primary" @click="paste"><ClipboardPaste :size="14" />{{ t('Coller ici ({n})', { n: clip.paths.length }) }}</button>
        <button v-if="selection.length" class="btn sm danger" @click="remove"><Trash2 :size="14" />{{ t('Supprimer') }}</button>
      </div>

      <div v-if="uploading" class="card col small"><span>{{ t('Envoi en cours…') }} {{ Math.round(uploading) }} %</span><div class="progress"><div :style="{ width: uploading + '%' }"></div></div></div>

      <div v-if="!entries.length" class="empty"><FolderOpen :size="44" />{{ t('Dossier vide — glissez des fichiers ici pour les envoyer') }}</div>
      <div v-else-if="grid" class="fgrid">
        <button v-for="e in entries" :key="e.path" class="fitem" :class="{ sel: selection.includes(e.path) }" @click="pick($event, e)" @dblclick="openEntry(e)">
          <img v-if="hasThumb(e) && !noThumb[e.path]" class="thumb" :src="thumbUrl(e.path)" loading="lazy" @error="noThumb[e.path] = true" />
          <component v-else :is="iconOf(e)" :size="38" :style="{ color: colorOf(e) }" />
          <span class="fname">{{ e.name }}</span>
          <span class="tiny faint">{{ e.is_dir ? '' : bytes(e.size) }}</span>
        </button>
      </div>
      <div v-else class="table-wrap">
        <table class="table small">
          <thead><tr><th>{{ t('Nom') }}</th><th>{{ t('Taille') }}</th><th>{{ t('Modifié') }}</th></tr></thead>
          <tbody>
            <tr v-for="e in entries" :key="e.path" :class="{ selected: selection.includes(e.path) }" @click="pick($event, e)" @dblclick="openEntry(e)">
              <td><div class="row"><component :is="iconOf(e)" :size="17" :style="{ color: colorOf(e) }" /><span>{{ e.name }}</span></div></td>
              <td>{{ e.is_dir ? '—' : bytes(e.size) }}</td>
              <td class="muted">{{ date(e.mtime) }}</td>
            </tr>
          </tbody>
        </table>
      </div>
      <LinkDialog v-if="linkFor" :path="linkFor" :enabled="linksOn" @enabled="linksOn = true" @close="linkFor = null" />
      <RemoteDialog v-if="remDlg" :edit="remDlg.name ? remDlg : null" @close="remDlg = null" @saved="remDlg = null; loadRemotes()" />
      <FilePreview v-if="pv" :items="pv.items" :start="pv.start" :can-edit="store.user.role !== 'readonly'" @close="pv = null" @edit="(e) => { pv = null; openApp(innerApps.editor, { key: e.path, path: e.path, title: e.name }) }" />
      <div v-if="drag" class="dropzone"><Upload :size="40" />{{ t('Déposez pour envoyer dans {d}', { d: cwd }) }}</div>
    </section>
  </div>
</template>

<script setup>
import { computed, onMounted, ref } from 'vue'
import {
  Home, HardDrive, Cloud, ArrowUp, RefreshCw, FolderPlus, Upload, Eye, List, LayoutGrid, Download, PencilLine, Copy,
  Scissors, ClipboardPaste, Trash2, FolderOpen, Folder, FileText, FileImage, FileVideo, FileAudio, FileArchive, File,
  FileCode2, Disc3, Film, Music, Image, Inbox,
} from 'lucide-vue-next'
import { api, bytes, date, downloadUrl, thumbUrl, upload } from '../api'
import FilePreview, { kindOf } from '../components/FilePreview.vue'
import RemoteDialog from '../components/RemoteDialog.vue'
import TrashView from '../components/TrashView.vue'
import SpaceAnalyzer from '../components/SpaceAnalyzer.vue'
import LinksView from '../components/LinksView.vue'
import LinkDialog from '../components/LinkDialog.vue'
import { Plus, Server, MoreHorizontal, PieChart, Link2, Search, SearchX } from 'lucide-vue-next'
import { store, openApp, toast, toastError, pollJobsSoon, waitJob } from '../store'
import { innerApps } from '../apps'
import { t } from '../i18n'

const props = defineProps({ path: String, search: String })
const roots = ref([])
const cwd = ref(props.path || '')
const entries = ref([])
const selection = ref([])
const hidden = ref(false)
const grid = ref(true)
const uploading = ref(0)
const drag = ref(false)
const clip = ref(null)
const fileInput = ref(null)
const mode = ref(props.search ? 'search' : 'files')
const sq = ref(props.search || '')
const lastQ = ref('')
const searchIn = ref('')
const results = ref([])
const resTrunc = ref(false)
const searching = ref(false)
async function doSearch(here) {
  const q = sq.value.trim()
  if (q.length < 2) return
  if (here !== null) searchIn.value = here ? cwd.value : searchIn.value
  mode.value = 'search'
  lastQ.value = q
  searching.value = true
  try {
    const r = await api.get('/files/search?q=' + encodeURIComponent(q) + (searchIn.value ? '&path=' + encodeURIComponent(searchIn.value) : ''))
    results.value = r.items
    resTrunc.value = r.truncated
  } catch (e) { toastError(e) } finally { searching.value = false }
}
function openResult(r) {
  if (r.dir) return go(r.path)
  go(r.path.slice(0, r.path.length - r.name.length - 1))
  setTimeout(() => { selection.value = [r.path] }, 400)
}
const linkFor = ref(null)
const linksOn = ref(false)
const shortcuts = [
  { n: 'Médias', p: '/DATA/Media', i: Film },
  { n: 'Documents', p: '/DATA/Documents', i: FileText },
  { n: 'Téléchargements', p: '/DATA/Downloads', i: Inbox },
  { n: 'Données des apps', p: '/DATA/AppData', i: Music },
  { n: 'ISO', p: '/DATA/ISOs', i: Disc3 },
  { n: 'Sauvegardes', p: '/DATA/Backups', i: Image },
]
const selected = computed(() => entries.value.filter((e) => selection.value.includes(e.path)))
const root = computed(() => roots.value.filter((r) => cwd.value.startsWith(r.path)).sort((a, b) => b.path.length - a.path.length)[0])
const parent = computed(() => (root.value && cwd.value !== root.value.path ? cwd.value.replace(/\/[^/]+\/?$/, '') || '/' : null))
const crumbs = computed(() => {
  const r = root.value
  if (!r) return [{ name: cwd.value, path: cwd.value }]
  const rest = cwd.value.slice(r.path.length).split('/').filter(Boolean)
  const out = [{ name: r.name, path: r.path }]
  let p = r.path
  for (const s of rest) { p += '/' + s; out.push({ name: s, path: p }) }
  return out
})
const ext = {
  img: ['jpg', 'jpeg', 'png', 'gif', 'webp', 'heic', 'bmp', 'svg'], vid: ['mp4', 'mkv', 'avi', 'mov', 'webm', 'm4v'],
  aud: ['mp3', 'flac', 'wav', 'ogg', 'm4a', 'aac'], arc: ['zip', 'tar', 'gz', 'xz', '7z', 'rar', 'zst'],
  code: ['js', 'ts', 'json', 'yml', 'yaml', 'xml', 'html', 'css', 'sh', 'py', 'rs', 'conf', 'ini', 'toml', 'env'],
  txt: ['txt', 'md', 'log', 'csv', 'nfo', 'srt'], disk: ['iso', 'img', 'qcow2', 'vdi', 'vmdk', 'ova'],
}
function iconOf(e) {
  if (e.is_dir) return Folder
  for (const [k, list] of Object.entries(ext)) if (list.includes(e.ext)) return { img: FileImage, vid: FileVideo, aud: FileAudio, arc: FileArchive, code: FileCode2, txt: FileText, disk: Disc3 }[k]
  return File
}
const colorOf = (e) => (e.is_dir ? '#ffb347' : ext.img.includes(e.ext) ? '#4ad3ff' : ext.vid.includes(e.ext) ? '#ff5d8f' : ext.aud.includes(e.ext) ? '#b05cff' : 'var(--muted)')

async function load() {
  try {
    const r = await api.get(`/files/list?path=${encodeURIComponent(cwd.value)}&hidden=${hidden.value}`)
    entries.value = r.entries
    selection.value = []
  } catch (e) { toastError(e) }
}
function go(p) { mode.value = 'files'; cwd.value = p; load() }
let last = null
function pick(ev, e) {
  if (ev.ctrlKey || ev.metaKey) {
    const i = selection.value.indexOf(e.path)
    i >= 0 ? selection.value.splice(i, 1) : selection.value.push(e.path)
  } else if (ev.shiftKey && last) {
    const a = entries.value.findIndex((x) => x.path === last), b = entries.value.findIndex((x) => x.path === e.path)
    selection.value = entries.value.slice(Math.min(a, b), Math.max(a, b) + 1).map((x) => x.path)
  } else selection.value = [e.path]
  last = e.path
}
const pv = ref(null)
const remotes = ref([])
const remDlg = ref(null)
const remMenu = ref(null)
async function loadRemotes() {
  if (store.user.role !== 'admin') return
  try { remotes.value = await api.get('/remotes'); roots.value = await api.get('/files/roots') } catch {}
}
async function mountRemote(r) {
  try { await api.post(`/remotes/${r.remote.name}`, { action: 'mount' }); toast(t('« {n} » connecté', { n: r.remote.name }), 'success'); remMenu.value = null; await loadRemotes(); go(r.path) } catch (e) { toastError(e) }
}
async function unmountRemote(r) {
  try { await api.post(`/remotes/${r.remote.name}`, { action: 'unmount' }); remMenu.value = null; if (cwd.value.startsWith(r.path)) go(roots.value[0].path); loadRemotes() } catch (e) { toastError(e) }
}
async function removeRemote(r) {
  if (!confirm(t('Retirer « {n} » ? Les fichiers sur l’autre machine ne sont pas supprimés.', { n: r.remote.name }))) return
  try { await api.del(`/remotes/${r.remote.name}`); remMenu.value = null; loadRemotes() } catch (e) { toastError(e) }
}
const noThumb = ref({})
const hasThumb = (e) => !e.is_dir && ['jpg', 'jpeg', 'png', 'gif', 'webp', 'avif', 'bmp', 'heic', 'mp4', 'mkv', 'mov', 'webm', 'm4v', 'avi', 'pdf'].includes(e.ext)
function openEntry(e) {
  if (e.is_dir) return go(e.path)
  if (kindOf(e.ext)) {
    const items = entries.value.filter((x) => !x.is_dir && kindOf(x.ext))
    return (pv.value = { items, start: items.findIndex((x) => x.path === e.path) })
  }
  if (e.size < 4096) return openApp(innerApps.editor, { key: e.path, path: e.path, title: e.name })
  download(e)
}
function preview(e) { openEntry(e) }
function download(e) { window.open(downloadUrl(e.path), '_blank') }
async function mkdir() {
  const n = prompt(t('Nom du nouveau dossier'))
  if (!n) return
  try { await api.post('/files/mkdir', { path: cwd.value + '/' + n }); load() } catch (e) { toastError(e) }
}
async function rename(e) {
  const n = prompt(t('Nouveau nom'), e.name)
  if (!n || n === e.name) return
  try { await api.post('/files/rename', { path: e.path, new_name: n }); load() } catch (er) { toastError(er) }
}
async function remove() {
  if (!confirm(t('Supprimer {n} élément(s) ? Dans un dossier partagé, ils vont à la corbeille (récupérables 30 jours) ; ailleurs, la suppression est définitive.', { n: selection.value.length }))) return
  try {
    const r = await api.post('/files/delete', { paths: selection.value })
    toast(r.trashed ? t('Mis à la corbeille') : t('Supprimé'), 'success')
    load()
  } catch (e) { toastError(e) }
}
function setClip(move) { clip.value = { paths: [...selection.value], move }; toast(move ? t('Coupé : allez dans le dossier de destination puis « Coller »') : t('Copié : allez dans le dossier de destination puis « Coller »')) }
async function paste() {
  try {
    const r = await api.post('/files/copy', { paths: clip.value.paths, dest: cwd.value, move: clip.value.move })
    clip.value = null
    pollJobsSoon()
    await waitJob(r.job)
    load()
  } catch (e) { toastError(e) }
}
async function doUpload(files) {
  if (!files.length) return
  uploading.value = 0.1
  try {
    await upload(`/files/upload?path=${encodeURIComponent(cwd.value)}`, files, (p) => (uploading.value = Math.max(0.1, p)))
    toast(t('{n} fichier(s) envoyé(s)', { n: files.length }), 'success')
    load()
  } catch (e) { toastError(e) } finally { uploading.value = 0 }
}
function onDrop(e) { drag.value = false; doUpload([...e.dataTransfer.files]) }

onMounted(async () => {
  if (props.search) { searchIn.value = ''; doSearch(null) }
  try { roots.value = await api.get('/files/roots') } catch (e) { toastError(e) }
  if (!cwd.value) cwd.value = roots.value[0]?.path || '/DATA'
  load()
  loadRemotes()
  api.get('/links').then((r) => (linksOn.value = r.enabled)).catch(() => {})
})
</script>

<style scoped>
.fm { position: relative; }
.crumbs { display: flex; align-items: center; gap: 2px; overflow-x: auto; min-width: 0; }
.crumb { background: none; border: none; color: var(--text); font: inherit; padding: 5px 8px; border-radius: 8px; cursor: pointer; white-space: nowrap; }
.crumb:hover { background: var(--panel-2); }
.crumb:not(:last-child)::after { content: '›'; margin-left: 8px; color: var(--faint); }
.selbar { padding: 8px 10px; border-radius: 12px; background: color-mix(in srgb, var(--accent) 10%, transparent); border: 1px solid color-mix(in srgb, var(--accent) 30%, transparent); }
.fgrid { display: grid; grid-template-columns: repeat(auto-fill, minmax(110px, 1fr)); gap: 6px; }
.fitem { display: flex; flex-direction: column; align-items: center; gap: 6px; padding: 12px 6px; border-radius: 12px; border: 1px solid transparent; background: none; color: var(--text); font: inherit; cursor: pointer; }
.remote { position: relative; cursor: pointer; }
.rmenu { position: absolute; left: 100%; top: 0; z-index: 20; width: 230px; display: flex; flex-direction: column; gap: 6px; padding: 10px; background: var(--glass-strong); }
.btn.xs { padding: 2px; height: auto; }
.thumb { width: 92px; height: 64px; object-fit: cover; border-radius: 8px; background: var(--panel); }
.fitem:hover { background: var(--panel); }
.fitem.sel { background: color-mix(in srgb, var(--accent) 16%, transparent); border-color: color-mix(in srgb, var(--accent) 40%, transparent); }
.fname { font-size: 12.5px; text-align: center; word-break: break-word; line-height: 1.25; display: -webkit-box; -webkit-line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
.table tr { cursor: default; user-select: none; }
.dropzone { position: absolute; inset: 10px; border: 2px dashed var(--accent); border-radius: 18px; background: color-mix(in srgb, var(--accent) 12%, var(--glass-strong)); display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 12px; font-size: 15px; pointer-events: none; }
.fsearch { display: flex; align-items: center; gap: 6px; height: 30px; padding: 0 10px; border-radius: 999px; background: var(--panel); border: 1px solid var(--border); color: var(--faint); width: 210px; }
.fsearch:focus-within { border-color: var(--accent); }
.fsearch input { flex: 1; min-width: 0; background: none; border: none; outline: none; color: var(--text); font: inherit; font-size: 13px; }
.srow { display: flex; align-items: center; gap: 10px; padding: 7px 10px; border-radius: 10px; border: none; background: none; color: var(--text); font: inherit; text-align: left; cursor: pointer; }
.srow:hover { background: var(--panel); }
</style>

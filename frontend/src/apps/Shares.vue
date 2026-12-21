<template>
  <div class="app">
    <nav class="app-side">
      <button class="nav" :class="{ active: tab === 'shares' }" @click="tab = 'shares'"><Share2 :size="17" />{{ t('Dossiers partagés') }}</button>
      <button class="nav" :class="{ active: tab === 'services' }" @click="tab = 'services'; loadServices()"><Server :size="17" />{{ t('Services') }}</button>
    </nav>
    <section class="app-main">
      <template v-if="tab === 'shares'">
        <div class="toolbar"><h2>{{ t('Dossiers partagés') }}</h2><div class="grow"></div><button class="btn primary sm" @click="edit()"><Plus :size="14" />{{ t('Nouveau partage') }}</button></div>
        <div v-if="!shares.length" class="empty"><Share2 :size="44" />{{ t('Aucun partage. Créez-en un pour accéder à vos fichiers depuis Windows, Mac, Linux ou un téléphone.') }}</div>
        <div v-for="s in shares" :key="s.name" class="card col">
          <div class="row between wrap">
            <div class="row"><div class="app-icon md" style="background: linear-gradient(135deg,#1fd1a0,#5bd96b)"><FolderOpen :size="20" /></div>
              <div><b>{{ s.name }}</b><div class="mono tiny muted">{{ s.path }}</div></div></div>
            <div class="row wrap">
              <span v-if="s.smb" class="badge info">SMB</span><span v-if="s.nfs" class="badge info">NFS</span><span v-if="s.webdav" class="badge info">WebDAV</span><span v-if="s.ftp" class="badge info">FTP/SFTP</span>
              <span v-if="s.timemachine" class="badge accent">Time Machine</span><span v-if="s.guest" class="badge warn">{{ t('Invité') }}</span>
              <button class="btn sm" @click="edit(s)"><Pencil :size="14" /></button>
              <button class="btn sm danger icon" @click="remove(s)"><Trash2 :size="14" /></button>
            </div>
          </div>
          <div class="urls">
            <div v-if="s.smb" class="url" @click="copy(s.urls.smb_windows)"><span class="tiny faint">Windows</span><code>{{ s.urls.smb_windows }}</code></div>
            <div v-if="s.smb" class="url" @click="copy(s.urls.smb_mac)"><span class="tiny faint">Mac / Linux</span><code>{{ s.urls.smb_mac }}</code></div>
            <div v-if="s.nfs" class="url" @click="copy(s.urls.nfs)"><span class="tiny faint">NFS</span><code>{{ s.urls.nfs }}</code></div>
            <div v-if="s.webdav" class="url" @click="copy(s.urls.webdav)"><span class="tiny faint">WebDAV</span><code>{{ s.urls.webdav }}</code></div>
            <div v-if="s.ftp" class="url" @click="copy(s.urls.ftp)"><span class="tiny faint">FTP</span><code>{{ s.urls.ftp }}</code></div>
            <div v-if="s.ftp" class="url" @click="copy(s.urls.sftp)"><span class="tiny faint">SFTP</span><code>{{ s.urls.sftp }}</code></div>
          </div>
          <div class="tiny muted">{{ accessText(s) }}</div>
        </div>
      </template>

      <template v-if="tab === 'services'">
        <h2>{{ t('Services de partage') }}</h2>
        <div class="table-wrap"><table class="table">
          <tbody><tr v-for="s in services" :key="s.name">
            <td><span class="dot" :class="s.active ? 'ok' : ''"></span></td>
            <td><b>{{ t(s.label) }}</b><div class="mono tiny faint">{{ s.name }}</div></td>
            <td>{{ s.active ? t('actif') : t('arrêté') }}</td>
            <td class="actions">
              <button v-if="!s.enabled" class="btn sm" @click="svc(s, 'enable')">{{ t('Activer') }}</button>
              <button v-else class="btn sm" @click="svc(s, 'disable')">{{ t('Désactiver') }}</button>
              <button class="btn sm icon" @click="svc(s, 'restart')"><RotateCcw :size="14" /></button>
            </td></tr></tbody></table></div>
      </template>
    </section>

    <Modal v-if="dlg" :title="dlg.isNew ? t('Nouveau partage') : t('Modifier le partage')" width="min(640px,96vw)" @close="dlg = null">
      <div class="form cols-2">
        <div class="field"><label>{{ t('Nom du partage') }}</label><input class="input" v-model.trim="dlg.s.name" :disabled="!dlg.isNew" placeholder="Films" @input="autoPath" /></div>
        <div class="field"><label>{{ t('Dossier') }}</label><input class="input mono" v-model.trim="dlg.s.path" list="rootsl" /><datalist id="rootsl"><option v-for="r in roots" :key="r.path" :value="r.path + '/'" /></datalist></div>
      </div>
      <div class="col">
        <span class="label">{{ t('Protocoles') }}</span>
        <div class="row wrap protos">
          <label class="check"><input type="checkbox" v-model="dlg.s.smb" />SMB (Windows, Mac)</label>
          <label class="check"><input type="checkbox" v-model="dlg.s.nfs" />NFS (Linux)</label>
          <label class="check"><input type="checkbox" v-model="dlg.s.webdav" />WebDAV</label>
          <label class="check"><input type="checkbox" v-model="dlg.s.ftp" />FTP / SFTP</label>
        </div>
        <label class="check" v-if="dlg.s.smb"><input type="checkbox" v-model="dlg.s.timemachine" />{{ t('Destination Time Machine (sauvegarde Mac)') }}</label>
        <label class="check" v-if="!dlg.s.timemachine"><input type="checkbox" v-model="dlg.s.recycle" />{{ t('Corbeille : les fichiers supprimés restent récupérables 30 jours') }}</label>
        <label class="check" v-if="dlg.s.smb"><input type="checkbox" v-model="dlg.s.guest" />{{ t('Accès invité sans mot de passe (SMB)') }}</label>
        <div v-if="dlg.s.nfs" class="field"><label>{{ t('Clients NFS autorisés') }}</label><input class="input mono" v-model="dlg.s.nfs_clients" placeholder="192.168.1.0/24" /></div>
      </div>
      <div v-if="!dlg.s.guest" class="col">
        <span class="label">{{ t('Droits (aucune case = tous les utilisateurs en lecture/écriture)') }}</span>
        <div class="table-wrap"><table class="table small">
          <thead><tr><th>{{ t('Utilisateur') }}</th><th>{{ t('Lecture') }}</th><th>{{ t('Lecture + écriture') }}</th></tr></thead>
          <tbody><tr v-for="u in users" :key="u"><td>{{ u }}</td>
            <td><input type="checkbox" :checked="dlg.s.ro_users.includes(u)" @change="toggle(dlg.s.ro_users, u, dlg.s.rw_users)" /></td>
            <td><input type="checkbox" :checked="dlg.s.rw_users.includes(u)" @change="toggle(dlg.s.rw_users, u, dlg.s.ro_users)" /></td></tr></tbody></table></div>
      </div>
      <template #footer><button class="btn" @click="dlg = null">{{ t('Annuler') }}</button><button class="btn primary" :disabled="!dlg.s.name || !dlg.s.path || busy" @click="save">{{ t('Enregistrer') }}</button></template>
    </Modal>
  </div>
</template>

<script setup>
import { onMounted, ref } from 'vue'
import { Share2, Server, Plus, FolderOpen, Pencil, Trash2, RotateCcw } from 'lucide-vue-next'
import { api } from '../api'
import { toast, toastError } from '../store'
import { t } from '../i18n'
import Modal from '../components/Modal.vue'

const tab = ref('shares')
const shares = ref([])
const users = ref([])
const services = ref([])
const roots = ref([])
const dlg = ref(null)
const busy = ref(false)
async function load() { try { const r = await api.get('/shares'); shares.value = r.shares; users.value = r.users } catch (e) { toastError(e) } }
async function loadServices() { try { services.value = await api.get('/system/services') } catch (e) { toastError(e) } }
function edit(s) {
  dlg.value = s
    ? { isNew: false, s: JSON.parse(JSON.stringify(s)) }
    : { isNew: true, s: { name: '', path: '/DATA/', smb: true, nfs: false, webdav: false, ftp: false, guest: false, timemachine: false, recycle: true, ro_users: [], rw_users: [], nfs_clients: '*' } }
}
function autoPath() { if (dlg.value.isNew) dlg.value.s.path = '/DATA/' + dlg.value.s.name }
function toggle(list, u, other) {
  const i = list.indexOf(u)
  if (i >= 0) list.splice(i, 1)
  else { list.push(u); const j = other.indexOf(u); if (j >= 0) other.splice(j, 1) }
}
async function save() {
  busy.value = true
  try { await api.put('/shares/' + dlg.value.s.name, dlg.value.s); toast(t('Partage enregistré'), 'success'); dlg.value = null; load() } catch (e) { toastError(e) } finally { busy.value = false }
}
async function remove(s) { if (confirm(t('Supprimer le partage {n} ? (les fichiers ne sont pas supprimés)', { n: s.name }))) try { await api.del('/shares/' + s.name); load() } catch (e) { toastError(e) } }
async function svc(s, action) { try { await api.post('/system/services', { name: s.name, action }); loadServices() } catch (e) { toastError(e) } }
function copy(v) { navigator.clipboard?.writeText(v); toast(t('Adresse copiée')) }
function accessText(s) {
  if (s.guest) return t('Accessible à tous sur le réseau local')
  if (!s.ro_users.length && !s.rw_users.length) return t('Tous les utilisateurs : lecture et écriture')
  return [s.rw_users.length ? t('Écriture') + ' : ' + s.rw_users.join(', ') : '', s.ro_users.length ? t('Lecture') + ' : ' + s.ro_users.join(', ') : ''].filter(Boolean).join(' · ')
}
onMounted(() => { load(); api.get('/files/roots').then((r) => (roots.value = r)) })
</script>

<style scoped>
.urls { display: grid; grid-template-columns: repeat(auto-fill, minmax(240px, 1fr)); gap: 6px; }
.url { display: flex; flex-direction: column; gap: 2px; padding: 8px 10px; border-radius: 10px; background: var(--panel); border: 1px solid var(--border); cursor: copy; }
.url code { word-break: break-all; }
.protos { gap: 18px; }
</style>

<template>
  <Modal :title="edit ? t('Modifier « {n} »', { n: edit.name }) : t('Connecter un NAS ou un dossier réseau')" width="min(620px,96vw)" @close="$emit('close')">
    <div class="row" style="gap: 6px">
      <button class="btn sm" :class="{ primary: f.kind === 'smb' }" @click="f.kind = 'smb'">SMB / Windows / Synology / QNAP</button>
      <button class="btn sm" :class="{ primary: f.kind === 'nfs' }" @click="f.kind = 'nfs'">NFS</button>
    </div>
    <div v-if="!edit" class="card col small">
      <div class="row between"><b>{{ t('Machines trouvées sur le réseau') }}</b><button class="btn sm" :disabled="scanning" @click="scan"><span v-if="scanning" class="spinner"></span><Radar v-else :size="14" />{{ t('Rechercher') }}</button></div>
      <div v-if="hosts.length" class="row wrap" style="gap: 6px">
        <button v-for="h in hosts" :key="h.host" class="btn sm" :class="{ primary: f.host === h.host }" @click="f.host = h.host; if (!f.name) f.name = slug(h.name)">
          <Server :size="14" />{{ h.name }} <span class="tiny faint mono">{{ h.host }}</span></button>
      </div>
      <div v-else-if="scanned" class="tiny faint">{{ t('Aucune machine annoncée : saisissez son adresse IP.') }}</div>
    </div>
    <div class="form cols-2">
      <div class="field"><label>{{ t('Adresse de la machine') }}</label><input class="input mono" v-model.trim="f.host" placeholder="192.168.1.30" /></div>
      <div class="field"><label>{{ t('Nom dans le NAS') }}</label><input class="input mono" v-model.trim="f.name" placeholder="nas-salon" :disabled="!!edit" /></div>
      <template v-if="f.kind === 'smb'">
        <div class="field"><label>{{ t('Utilisateur') }} <span class="faint">({{ t('vide = invité') }})</span></label><input class="input" v-model.trim="f.username" autocomplete="off" /></div>
        <div class="field"><label>{{ t('Mot de passe') }}</label><input class="input" type="password" v-model="f.password" autocomplete="new-password" :placeholder="edit ? t('inchangé') : ''" /></div>
      </template>
      <div class="field span-2">
        <label>{{ f.kind === 'smb' ? t('Partage') : t('Dossier exporté') }}</label>
        <div class="row">
          <input class="input mono" v-model.trim="f.share" :placeholder="f.kind === 'smb' ? 'Backup' : '/volume1/backup'" />
          <button class="btn sm" :disabled="!f.host || listing" @click="listShares"><span v-if="listing" class="spinner"></span>{{ t('Lister') }}</button>
        </div>
        <div v-if="shares.length" class="row wrap" style="gap: 6px; margin-top: 6px">
          <button v-for="s in shares" :key="s" class="btn sm" :class="{ primary: f.share === s }" @click="f.share = s"><FolderOpen :size="14" />{{ s }}</button>
        </div>
        <div v-if="listErr" class="tiny danger-text">{{ listErr }}</div>
      </div>
      <div v-if="f.kind === 'smb'" class="field"><label>{{ t('Version SMB') }}</label>
        <select class="select" v-model="f.version"><option value="auto">{{ t('Automatique') }}</option><option>3.1.1</option><option>3.0</option><option>2.1</option><option value="1.0">1.0 ({{ t('très vieux NAS') }})</option></select></div>
      <div class="field col" style="gap: 6px; justify-content: flex-end">
        <label class="check"><input type="checkbox" v-model="f.read_only" />{{ t('Lecture seule') }}</label>
        <label class="check"><input type="checkbox" v-model="f.automount" />{{ t('Reconnecter au démarrage') }}</label>
      </div>
    </div>
    <div class="notice info small"><Info :size="16" />{{ t('Le dossier apparaîtra dans Fichiers et pourra servir de destination dans Sauvegardes (copie vers un autre NAS).') }}</div>
    <div v-if="err" class="notice danger small">{{ err }}</div>
    <template #footer>
      <button class="btn" @click="$emit('close')">{{ t('Annuler') }}</button>
      <button class="btn primary" :disabled="busy || !f.host || !f.share || !f.name" @click="save"><span v-if="busy" class="spinner"></span>{{ t('Connecter') }}</button>
    </template>
  </Modal>
</template>

<script setup>
import { reactive, ref } from 'vue'
import { Radar, Server, FolderOpen, Info } from 'lucide-vue-next'
import { api } from '../api'
import { toast } from '../store'
import { t } from '../i18n'
import Modal from './Modal.vue'

const props = defineProps({ edit: Object })
const emit = defineEmits(['close', 'saved'])
const f = reactive({ kind: 'smb', host: '', name: '', username: '', password: '', share: '', version: 'auto', read_only: false, automount: true, domain: '', ...(props.edit || {}) })
const hosts = ref([])
const scanning = ref(false)
const scanned = ref(false)
const shares = ref([])
const listing = ref(false)
const listErr = ref('')
const err = ref('')
const busy = ref(false)
const slug = (s) => s.toLowerCase().normalize('NFD').replace(/[\u0300-\u036f]/g, '').replace(/[^a-z0-9_-]+/g, '-').replace(/^-|-$/g, '').slice(0, 40)

async function scan() {
  scanning.value = true
  try { hosts.value = (await api.post('/remotes/discover', {})).hosts } catch (e) { err.value = e.message } finally { scanning.value = false; scanned.value = true }
}
async function listShares() {
  listing.value = true; listErr.value = ''; shares.value = []
  try {
    const r = await api.post('/remotes/discover', { host: f.host, username: f.username, password: f.password })
    shares.value = f.kind === 'smb' ? r.smb : r.nfs
    if (!shares.value.length) listErr.value = r.error || t('Aucun partage trouvé')
  } catch (e) { listErr.value = e.message } finally { listing.value = false }
}
async function save() {
  busy.value = true; err.value = ''
  try { await api.post('/remotes', { ...f }); toast(t('« {n} » connecté', { n: f.name }), 'success'); emit('saved') } catch (e) { err.value = e.message } finally { busy.value = false }
}
</script>

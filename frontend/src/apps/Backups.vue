<template>
  <div class="app-main">
    <div class="toolbar"><h2>{{ t('Sauvegardes') }}</h2><div class="grow"></div><button class="btn primary sm" @click="edit()"><Plus :size="14" />{{ t('Nouvelle sauvegarde') }}</button></div>
    <NasBackup ref="nb" :remotes="remotes" :roots="roots" />
    <h4>{{ t('Copies de dossiers') }}</h4>
    <div class="notice info small"><Info :size="16" />{{ t('Copiez automatiquement un dossier vers un autre disque, un autre volume, ou un cloud (Google Drive, iCloud, OneDrive…). Mode « miroir » : la destination devient une copie exacte (les fichiers supprimés le sont aussi).') }}</div>
    <div v-if="!jobs.length" class="empty"><ArchiveRestore :size="44" />{{ t('Aucune sauvegarde programmée') }}</div>
    <div v-for="b in jobs" :key="b.id" class="card row wrap job">
      <div class="app-icon md" style="background: linear-gradient(135deg,#f7b733,#fc4a1a)"><component :is="b.mode === 'rclone' ? Cloud : HardDrive" :size="20" /></div>
      <div class="col" style="gap: 3px; flex: 1; min-width: 220px">
        <b>{{ b.name }} <span v-if="!b.enabled" class="badge">{{ t('désactivée') }}</span></b>
        <span class="mono tiny muted">{{ b.source }} → {{ b.dest }}</span>
        <span class="tiny muted">{{ schedText(b.schedule) }} · {{ b.delete_extra ? t('miroir') : t('copie') }}</span>
        <span class="tiny" :class="b.last_status === 'ok' ? 'ok-text' : b.last_status ? 'danger-text' : 'faint'">{{ b.last_run ? t('Dernière : {d}', { d: date(b.last_run) }) + ' — ' + b.last_status : t('Jamais exécutée') }}</span>
      </div>
      <button class="btn sm" @click="run(b)"><Play :size="14" />{{ t('Lancer') }}</button>
      <button class="btn sm icon" @click="edit(b)"><Pencil :size="14" /></button>
      <button class="btn sm danger icon" @click="remove(b)"><Trash2 :size="14" /></button>
    </div>

    <Modal v-if="dlg" :title="dlg.id ? t('Modifier la sauvegarde') : t('Nouvelle sauvegarde')" width="min(620px,96vw)" @close="dlg = null">
      <div class="form cols-2">
        <div class="field span-2"><label>{{ t('Nom') }}</label><input class="input" v-model="dlg.name" /></div>
        <div class="field span-2"><label>{{ t('Dossier source') }}</label><input class="input mono" v-model.trim="dlg.source" placeholder="/DATA/Documents" /></div>
        <div class="field"><label>{{ t('Type de destination') }}</label><select class="select" v-model="dlg.mode"><option value="rsync">{{ t('Disque / volume du NAS') }}</option><option value="rclone">{{ t('Cloud') }}</option></select></div>
        <div class="field" v-if="dlg.mode === 'rsync'"><label>{{ t('Dossier de destination') }}</label><input class="input mono" v-model.trim="dlg.dest" list="pl" placeholder="/mnt/pools/sauvegarde/Documents" /><datalist id="pl"><option v-for="r in roots" :key="r.path" :value="r.path + '/'" /></datalist></div>
        <div class="field" v-else><label>{{ t('Destination cloud') }}</label>
          <div class="row"><select class="select" v-model="dlg.remote"><option v-for="r in remotes" :key="r.name" :value="r.name">{{ r.name }} ({{ r.label }})</option></select>
            <input class="input mono" v-model.trim="dlg.remotePath" placeholder="NAS/Documents" /></div></div>
        <div class="field"><label>{{ t('Fréquence') }}</label><select class="select" v-model="dlg.schedule.kind"><option value="manual">{{ t('Manuelle') }}</option><option value="hourly">{{ t('Toutes les heures') }}</option><option value="daily">{{ t('Tous les jours') }}</option><option value="weekly">{{ t('Chaque semaine') }}</option></select></div>
        <div class="field" v-if="dlg.schedule.kind === 'weekly'"><label>{{ t('Jour') }}</label><select class="select" v-model.number="dlg.schedule.weekday"><option v-for="(d, i) in days" :key="i" :value="i">{{ t(d) }}</option></select></div>
        <div class="field" v-if="['daily', 'weekly'].includes(dlg.schedule.kind)"><label>{{ t('Heure') }}</label><input class="input" type="time" :value="hhmm" @input="setTime" /></div>
        <div class="field" v-if="dlg.schedule.kind === 'hourly'"><label>{{ t('Minute') }}</label><input class="input" type="number" min="0" max="59" v-model.number="dlg.schedule.minute" /></div>
        <label class="check span-2"><input type="checkbox" v-model="dlg.delete_extra" />{{ t('Mode miroir (supprimer dans la destination ce qui n’existe plus dans la source)') }}</label>
        <label class="check span-2"><input type="checkbox" v-model="dlg.enabled" />{{ t('Activée') }}</label>
      </div>
      <template #footer><button class="btn" @click="dlg = null">{{ t('Annuler') }}</button><button class="btn primary" @click="save">{{ t('Enregistrer') }}</button></template>
    </Modal>
  </div>
</template>

<script setup>
import { computed, onMounted, ref } from 'vue'
import { Plus, Info, ArchiveRestore, Cloud, HardDrive, Play, Pencil, Trash2 } from 'lucide-vue-next'
import { api, date } from '../api'
import { toast, toastError, pollJobsSoon } from '../store'
import { t } from '../i18n'
import Modal from '../components/Modal.vue'
import NasBackup from './NasBackup.vue'

const jobs = ref([])
const remotes = ref([])
const roots = ref([])
const dlg = ref(null)
const days = ['Lundi', 'Mardi', 'Mercredi', 'Jeudi', 'Vendredi', 'Samedi', 'Dimanche']
const hhmm = computed(() => `${String(dlg.value.schedule.hour).padStart(2, '0')}:${String(dlg.value.schedule.minute).padStart(2, '0')}`)
function setTime(e) { const [h, m] = e.target.value.split(':'); dlg.value.schedule.hour = +h; dlg.value.schedule.minute = +m }
function schedText(s) {
  const tm = `${String(s.hour).padStart(2, '0')}:${String(s.minute).padStart(2, '0')}`
  return { manual: t('Manuelle'), hourly: t('Toutes les heures à :{m}', { m: String(s.minute).padStart(2, '0') }), daily: t('Tous les jours à {h}', { h: tm }), weekly: t('Chaque {d} à {h}', { d: t(days[s.weekday]).toLowerCase(), h: tm }) }[s.kind]
}
async function load() { try { jobs.value = await api.get('/backups') } catch (e) { toastError(e) } }
function edit(b) {
  if (b) {
    const [remote, ...rest] = b.mode === 'rclone' ? b.dest.split(':') : ['', '']
    dlg.value = { ...JSON.parse(JSON.stringify(b)), remote, remotePath: rest.join(':') }
  } else dlg.value = { name: '', source: '/DATA/Documents', dest: '', mode: 'rsync', remote: remotes.value[0]?.name || '', remotePath: 'NAS', schedule: { kind: 'daily', hour: 3, minute: 0, weekday: 0 }, delete_extra: false, enabled: true }
}
async function save() {
  const b = { ...dlg.value }
  if (b.mode === 'rclone') b.dest = `${b.remote}:${b.remotePath}`
  try {
    if (b.id) await api.put('/backups/' + b.id, b)
    else await api.post('/backups', b)
    dlg.value = null
    load()
  } catch (e) { toastError(e) }
}
async function run(b) { try { await api.post(`/backups/${b.id}/run`); toast(t('Sauvegarde lancée'), 'success'); pollJobsSoon() } catch (e) { toastError(e) } }
async function remove(b) { if (confirm(t('Supprimer la sauvegarde {n} ? (les fichiers copiés restent)', { n: b.name }))) try { await api.del('/backups/' + b.id); load() } catch (e) { toastError(e) } }
const nb = ref(null)
const onJob = (e) => { if (e.detail.kind === 'backup') { load(); nb.value?.load() } }
onMounted(() => {
  load()
  api.get('/cloud').then((r) => (remotes.value = r)).catch(() => {})
  api.get('/files/roots').then((r) => (roots.value = r)).catch(() => {})
  window.addEventListener('nb-job-done', onJob)
})
</script>

<style scoped>
.app-main { height: 100%; }
.job { padding: 12px 14px; }
</style>

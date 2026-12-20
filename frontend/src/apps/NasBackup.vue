<template>
  <div class="card col nb">
    <div class="row wrap">
      <div class="app-icon md" style="background: linear-gradient(135deg,#34a853,#4285f4)"><CloudUpload :size="20" /></div>
      <div class="col" style="gap: 3px; flex: 1; min-width: 220px">
        <b>{{ t('Sauvegarde complète du NAS') }} <span class="badge" :class="c.enabled ? 'ok' : ''">{{ c.enabled ? t('active') : t('désactivée') }}</span> <span v-if="c.encrypt" class="badge info"><Lock :size="11" /> {{ t('chiffrée') }}</span></b>
        <span class="tiny muted">{{ c.remote ? `${c.remote}:${c.folder}` : t('aucun cloud choisi') }} · {{ t('chaque jour à {h}', { h: c.time }) }}{{ c.days.length ? ' (' + c.days.map((d) => t(dn[d])).join(', ') + ')' : '' }}</span>
        <span class="tiny muted">{{ c.include_config ? t('Configuration') + ' + ' : '' }}{{ c.folders.length }} {{ t('dossier(s)') }}<template v-if="c.last_size"> · {{ bytes(c.last_size) }} {{ t('sur le cloud') }}</template></span>
        <span class="tiny" :class="c.last_status === 'ok' ? 'ok-text' : c.last_status ? 'danger-text' : 'faint'">{{ c.last_run ? t('Dernière : {d}', { d: date(c.last_run) }) + ' — ' + c.last_status : t('Jamais exécutée') }}</span>
      </div>
      <button class="btn sm primary" :disabled="!c.remote" @click="runNow"><Play :size="14" />{{ t('Sauvegarder maintenant') }}</button>
      <button class="btn sm" :disabled="!c.remote" @click="openRestore"><ArchiveRestore :size="14" />{{ t('Restaurer') }}</button>
      <button class="btn sm icon" @click="dlg = JSON.parse(JSON.stringify(c)); dlg.passphrase = ''"><Settings :size="14" /></button>
    </div>

    <Modal v-if="dlg" :title="t('Sauvegarde complète du NAS')" width="min(660px,96vw)" @close="dlg = null">
      <div v-if="!remotes.length" class="notice warn small"><AlertTriangle :size="16" />{{ t('Ajoutez d’abord un disque cloud (Google Drive…) dans l’application Cloud.') }}</div>
      <div class="form cols-2">
        <label class="check span-2"><input type="checkbox" v-model="dlg.enabled" />{{ t('Sauvegarde automatique') }}</label>
        <div class="field"><label>{{ t('Disque cloud') }}</label><select class="select" v-model="dlg.remote"><option v-for="r in remotes" :key="r.name" :value="r.name">{{ r.name }} ({{ r.label }})</option></select></div>
        <div class="field"><label>{{ t('Dossier sur le cloud') }}</label><input class="input mono" v-model.trim="dlg.folder" /></div>
        <div class="field"><label>{{ t('Heure') }}</label><input class="input" type="time" v-model="dlg.time" /></div>
        <div class="field"><label>{{ t('Jours (aucun = tous)') }}</label>
          <div class="row wrap" style="gap: 4px"><button v-for="(d, i) in dn" :key="i" class="btn xs" :class="{ primary: dlg.days.includes(i) }" @click="toggleDay(i)">{{ t(d) }}</button></div></div>
        <label class="check span-2"><input type="checkbox" v-model="dlg.include_config" />{{ t('Configuration du NAS (comptes, partages, apps, VM, réglages, disques cloud)') }}</label>
        <div class="field span-2"><label>{{ t('Dossiers de données') }}</label>
          <div class="col" style="gap: 4px">
            <div v-for="(f, i) in dlg.folders" :key="i" class="row"><Folder :size="14" /><span class="mono small grow">{{ f }}</span><button class="btn xs danger" @click="dlg.folders.splice(i, 1)"><X :size="12" /></button></div>
            <div class="row"><input class="input mono" v-model.trim="newFolder" list="nbroots" placeholder="/DATA/Media" /><datalist id="nbroots"><option v-for="s in suggestions" :key="s" :value="s" /></datalist><button class="btn sm" :disabled="!newFolder" @click="dlg.folders.push(newFolder); newFolder = ''"><Plus :size="14" /></button></div>
          </div></div>
        <div class="field"><label>{{ t('Archives de configuration gardées') }}</label><input class="input" type="number" min="1" max="365" v-model.number="dlg.keep_configs" /></div>
        <div class="field"><label>{{ t('Anciennes versions gardées (jours)') }}</label><input class="input" type="number" min="0" max="3650" v-model.number="dlg.keep_versions_days" /></div>
        <div class="field"><label>{{ t('Limite de débit (Mo/s, 0 = illimité)') }}</label><input class="input" type="number" min="0" v-model.number="dlg.bwlimit_mb" /></div>
        <div class="field"></div>
        <label class="check span-2"><input type="checkbox" v-model="dlg.encrypt" />{{ t('Chiffrer sur le NAS avant l’envoi (le cloud ne voit que des fichiers illisibles)') }}</label>
        <div v-if="dlg.encrypt" class="field span-2"><label>{{ t('Phrase secrète') }} <span v-if="hasKey" class="faint">({{ t('déjà enregistrée : laissez vide pour la garder') }})</span></label>
          <input class="input" type="password" v-model="dlg.passphrase" autocomplete="new-password" />
          <span class="tiny warn-text">{{ t('Notez-la en lieu sûr : sans elle, la sauvegarde est irrécupérable (même par vous).') }}</span></div>
      </div>
      <template #footer><button class="btn" @click="dlg = null">{{ t('Annuler') }}</button><button class="btn primary" @click="saveConf">{{ t('Enregistrer') }}</button></template>
    </Modal>

    <Modal v-if="rs" :title="t('Restaurer depuis le cloud')" width="min(640px,96vw)" @close="rs = null">
      <div v-if="!rs.data" class="row"><span class="spinner"></span>{{ t('Lecture du cloud…') }}</div>
      <template v-else>
        <h4>{{ t('Dossiers') }}</h4>
        <div v-for="f in rs.data.folders" :key="f" class="row rrow"><Folder :size="15" /><span class="mono small grow">{{ f }}</span>
          <button class="btn sm" @click="restore('folder', f, '')">{{ t('À sa place') }}</button>
          <button class="btn sm" @click="restoreElsewhere(f)">{{ t('Ailleurs…') }}</button></div>
        <h4>{{ t('Configuration') }}</h4>
        <div v-if="!rs.data.configs.length" class="tiny faint">{{ t('Aucune archive') }}</div>
        <div v-for="f in rs.data.configs.slice(0, 10)" :key="f" class="row rrow"><Settings :size="15" /><span class="mono small grow">{{ f }}</span>
          <button class="btn sm danger" @click="restoreConfig(f)">{{ t('Restaurer') }}</button></div>
        <div class="notice info small"><Info :size="16" />{{ t('Les fichiers existants plus récents sur le NAS ne sont pas écrasés. Les anciennes versions des fichiers sont dans le dossier « versions » du cloud.') }}</div>
      </template>
    </Modal>
  </div>
</template>

<script setup>
import { computed, onMounted, ref } from 'vue'
import { CloudUpload, Lock, Play, ArchiveRestore, Settings, AlertTriangle, Folder, X, Plus, Info } from 'lucide-vue-next'
import { api, bytes, date } from '../api'
import { toast, toastError, pollJobsSoon } from '../store'
import { t } from '../i18n'
import Modal from '../components/Modal.vue'

const props = defineProps({ remotes: Array, roots: Array })
const c = ref({ enabled: false, remote: '', folder: '', folders: [], days: [], time: '03:00' })
const hasKey = ref(false)
const dlg = ref(null)
const rs = ref(null)
const newFolder = ref('')
const dn = ['Lun', 'Mar', 'Mer', 'Jeu', 'Ven', 'Sam', 'Dim']
const remotes = computed(() => props.remotes || [])
const suggestions = computed(() => ['/DATA/Documents', '/DATA/Media', '/DATA/AppData', '/DATA/Backups', '/DATA/VMs', ...(props.roots || []).map((r) => r.path)])
function toggleDay(i) { const s = new Set(dlg.value.days); s.has(i) ? s.delete(i) : s.add(i); dlg.value.days = [...s].sort() }
async function load() { try { const r = await api.get('/nasbackup'); c.value = r.config; hasKey.value = r.has_passphrase } catch {} }
async function saveConf() {
  try { const r = await api.put('/nasbackup', dlg.value); if (r.folder !== dlg.value.folder) toast(t('Nouveau dossier : {f}', { f: r.folder })); dlg.value = null; toast(t('Réglages enregistrés'), 'success'); load() } catch (e) { toastError(e) }
}
async function runNow() { try { await api.post('/nasbackup/run'); toast(t('Sauvegarde lancée'), 'success'); pollJobsSoon() } catch (e) { toastError(e) } }
async function openRestore() {
  rs.value = { data: null }
  try { rs.value.data = await api.get('/nasbackup/snapshots') } catch (e) { toastError(e); rs.value = null }
}
async function restore(kind, item, dest) {
  try { await api.post('/nasbackup/restore', { kind, item, dest }); toast(t('Restauration lancée'), 'success'); pollJobsSoon(); rs.value = null } catch (e) { toastError(e) }
}
function restoreElsewhere(f) {
  const d = prompt(t('Dossier où restaurer « {f} » :', { f }), '/DATA/Restauration' + f.slice(f.lastIndexOf('/')))
  if (d) restore('folder', f, d)
}
function restoreConfig(f) {
  if (!confirm(t('Remplacer TOUTE la configuration actuelle (comptes, partages, apps, VM…) par celle du {f} ? L’interface va redémarrer.', { f: f.replace('nasbyoni-config-', '').replace('.tar.gz', '') }))) return
  restore('config', f, '')
}
onMounted(load)
defineExpose({ load })
</script>

<style scoped>
.nb { border-color: color-mix(in srgb, #34a853 40%, var(--border)); }
.rrow { padding: 6px 8px; border-radius: 8px; background: var(--panel); }
.btn.xs { padding: 3px 7px; font-size: 11px; height: auto; }
</style>

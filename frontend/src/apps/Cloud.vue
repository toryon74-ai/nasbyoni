<template>
  <div class="app-main">
    <div class="toolbar"><h2>{{ t('Disques cloud') }}</h2><div class="grow"></div>
      <button class="btn sm" @click="load"><RefreshCw :size="14" /></button>
      <button class="btn sm primary" @click="startAdd"><Plus :size="14" />{{ t('Connecter un cloud') }}</button></div>
    <div class="notice info small"><Info :size="16" /><div>{{ t('Vos comptes cloud apparaissent comme des disques dans le gestionnaire de fichiers (/mnt/cloud). Pour protéger vos données avec un cloud, créez une sauvegarde automatique « miroir » vers ce cloud dans l’application Sauvegardes : un vrai RAID avec un disque Internet serait beaucoup trop lent et fragile.') }}</div></div>

    <div v-if="!remotes.length" class="empty"><Cloud :size="44" />{{ t('Aucun cloud connecté') }}</div>
    <div class="cards">
      <div v-for="r in remotes" :key="r.name" class="card col">
        <div class="row"><div class="app-icon md" style="background: linear-gradient(135deg,#3ec6ff,#8fe3ff)"><Cloud :size="20" /></div>
          <div class="col" style="gap: 2px"><b>{{ r.name }}</b><span class="tiny muted">{{ r.label }}</span></div>
          <span class="badge right" :class="r.mounted ? 'ok' : ''">{{ r.mounted ? t('monté') : t('démonté') }}</span></div>
        <div class="mono tiny faint">{{ r.path }}</div>
        <div v-if="about[r.name]" class="col small" style="gap: 4px">
          <div class="progress"><div :style="{ width: (about[r.name].total ? (about[r.name].used / about[r.name].total) * 100 : 0) + '%' }"></div></div>
          <span class="tiny muted">{{ bytes(about[r.name].used) }} / {{ bytes(about[r.name].total) }}</span>
        </div>
        <div class="row wrap">
          <button v-if="!r.mounted" class="btn sm" @click="act(r, 'mount')"><Plug :size="14" />{{ t('Monter') }}</button>
          <button v-else class="btn sm" @click="act(r, 'unmount')"><Unplug :size="14" />{{ t('Démonter') }}</button>
          <button class="btn sm" @click="loadAbout(r)"><Gauge :size="14" />{{ t('Espace') }}</button>
          <div class="grow"></div>
          <button class="btn sm danger icon" @click="remove(r)"><Trash2 :size="14" /></button>
        </div>
      </div>
    </div>

    <Modal v-if="dlg" :title="t('Connecter un cloud')" width="min(640px,96vw)" @close="dlg = null">
      <template v-if="dlg.step === 'provider'">
        <div class="prov">
          <button v-for="p in providers" :key="p.id" class="card hover pcard" :class="{ sel: dlg.provider === p.id }" @click="dlg.provider = p.id; dlg.auth = p.auth; if (!dlg.name) dlg.name = p.id">
            <Cloud :size="18" /><b>{{ p.name }}</b>
          </button>
        </div>
        <div class="field"><label>{{ t('Nom de ce disque') }}</label><input class="input" v-model.trim="dlg.name" placeholder="gdrive" /></div>
      </template>
      <template v-else-if="dlg.step === 'question'">
        <div v-if="dlg.q.option" class="col">
          <b>{{ dlg.q.option.name }}</b>
          <div class="small muted pre">{{ dlg.q.option.help }}</div>
          <div v-if="dlg.q.option.name === 'config_token'" class="notice warn small"><KeyRound :size="16" /><div>
            {{ t('Autorisation : sur votre ordinateur (Windows / Mac / Linux), installez rclone (rclone.org/downloads) puis lancez :') }}
            <pre class="log" style="margin: 6px 0">rclone authorize "{{ dlg.provider }}"</pre>
            {{ t('Connectez-vous dans le navigateur qui s’ouvre, puis collez ici le jeton JSON affiché.') }}
          </div></div>
          <select v-if="dlg.q.option.examples && dlg.q.option.examples.length && dlg.q.option.exclusive" class="select" v-model="dlg.answer">
            <option v-for="ex in dlg.q.option.examples" :key="ex.Value" :value="ex.Value">{{ ex.Value }} — {{ ex.Help }}</option>
          </select>
          <template v-else>
            <textarea v-if="dlg.q.option.name === 'config_token'" class="input" rows="4" v-model="dlg.answer"></textarea>
            <input v-else class="input" :type="dlg.q.option.is_password ? 'password' : 'text'" v-model="dlg.answer" :placeholder="String(dlg.q.option.default ?? '')" />
            <div v-if="dlg.q.option.examples && dlg.q.option.examples.length" class="row wrap">
              <button v-for="ex in dlg.q.option.examples.slice(0, 8)" :key="ex.Value" class="btn sm" @click="dlg.answer = ex.Value">{{ ex.Value }}</button>
            </div>
          </template>
        </div>
        <div v-if="dlg.q.error" class="notice danger small">{{ dlg.q.error }}</div>
      </template>
      <template #footer>
        <button class="btn" @click="dlg = null">{{ t('Annuler') }}</button>
        <button v-if="dlg.step === 'provider'" class="btn primary" :disabled="!dlg.provider || !dlg.name || busy" @click="create"><span v-if="busy" class="spinner"></span>{{ t('Continuer') }}</button>
        <button v-else class="btn primary" :disabled="busy" @click="answer"><span v-if="busy" class="spinner"></span>{{ t('Valider') }}</button>
      </template>
    </Modal>
  </div>
</template>

<script setup>
import { onMounted, ref } from 'vue'
import { RefreshCw, Plus, Info, Cloud, Plug, Unplug, Gauge, Trash2, KeyRound } from 'lucide-vue-next'
import { api, bytes } from '../api'
import { toast, toastError } from '../store'
import { t } from '../i18n'
import Modal from '../components/Modal.vue'

const remotes = ref([])
const providers = ref([])
const about = ref({})
const dlg = ref(null)
const busy = ref(false)
async function load() { try { remotes.value = await api.get('/cloud') } catch (e) { toastError(e) } }
function startAdd() { dlg.value = { step: 'provider', provider: '', name: '', auth: '', q: null, answer: '' } }
function handle(step) {
  if (step.done) {
    toast(t('Cloud connecté et monté'), 'success')
    dlg.value = null
    load()
    return
  }
  dlg.value.step = 'question'
  dlg.value.q = step
  const o = step.option || {}
  dlg.value.answer = o.default === undefined || o.default === null ? '' : String(o.default)
  if (o.exclusive && o.examples?.length && !dlg.value.answer) dlg.value.answer = o.examples[0].Value
}
async function create() {
  busy.value = true
  try { handle(await api.post('/cloud', { name: dlg.value.name, provider: dlg.value.provider, params: {} })) } catch (e) { toastError(e) } finally { busy.value = false }
}
async function answer() {
  busy.value = true
  try { handle(await api.post(`/cloud/${dlg.value.name}/continue`, { state: dlg.value.q.state, result: dlg.value.answer })) } catch (e) { toastError(e) } finally { busy.value = false }
}
async function act(r, a) { try { await api.post(`/cloud/${r.name}/${a}`); setTimeout(load, 1500) } catch (e) { toastError(e) } }
async function loadAbout(r) { try { about.value[r.name] = await api.get(`/cloud/${r.name}/about`) } catch (e) { toastError(e) } }
async function remove(r) { if (confirm(t('Déconnecter {n} ? (les fichiers dans le cloud ne sont pas supprimés)', { n: r.name }))) try { await api.del('/cloud/' + r.name); load() } catch (e) { toastError(e) } }
onMounted(() => { load(); api.get('/cloud/providers').then((p) => (providers.value = p)) })
</script>

<style scoped>
.app-main { height: 100%; }
.prov { display: grid; grid-template-columns: repeat(auto-fill, minmax(170px, 1fr)); gap: 8px; }
.pcard { display: flex; align-items: center; gap: 8px; padding: 12px; font: inherit; color: inherit; text-align: left; }
.pcard.sel { border-color: var(--accent); background: color-mix(in srgb, var(--accent) 14%, transparent); }
.pre { white-space: pre-wrap; max-height: 160px; overflow: auto; }
</style>

<template>
  <div class="app">
    <section class="app-main col" style="gap: 14px">
      <div class="card col">
        <div class="row between wrap">
          <div><b>{{ t('Mise à jour automatique') }}</b>
            <div class="tiny muted">{{ t('Chaque nuit à l’heure choisie : version de sécurité, téléchargement, redémarrage, puis vérification. Si l’appli ne repart pas, l’ancienne version est remise toute seule.') }}</div></div>
          <label class="switch"><input type="checkbox" :checked="d.auto_update" @change="setAuto({ enabled: $event.target.checked })" /><span></span></label>
        </div>
        <div v-if="d.auto_update" class="row small">
          <span class="muted">{{ t('Heure (pour toutes les applis)') }}</span>
          <select class="select" style="width: auto" :value="d.hour" @change="setAuto({ hour: +$event.target.value })">
            <option v-for="h in 24" :key="h" :value="h - 1">{{ String(h - 1).padStart(2, '0') }}:00</option>
          </select>
        </div>
      </div>

      <div class="card col">
        <div class="row between wrap">
          <div><b>{{ t('Sauvegarde en un clic') }}</b>
            <div class="tiny muted">{{ t('Configuration, version des images et données de l’appli ({p}, {s}). Gardée jusqu’à ce que vous la supprimiez.', { p: d.appdata, s: bytes(d.appdata_size) }) }}</div></div>
          <button class="btn primary" :disabled="busy" @click="backup"><span v-if="busy" class="spinner"></span><Archive v-else :size="15" />{{ t('Sauvegarder maintenant') }}</button>
        </div>
        <div class="tiny faint">{{ t('Les dossiers de médias ou de documents montés dans l’appli ne sont pas copiés ici (ils sont protégés par la sauvegarde du NAS).') }}</div>
      </div>

      <div class="row between"><h4 style="margin: 0">{{ t('Versions') }}</h4><span class="tiny muted">{{ t('Une version est créée à chaque modification que vous faites (gardée {n} jours) · {s} au total', { n: d.keep_days, s: bytes(d.total) }) }}</span></div>
      <div v-if="!d.items.length" class="empty"><History :size="40" />{{ t('Aucune version pour l’instant') }}</div>
      <div v-for="s in d.items" :key="s.id" class="card row between wrap" style="padding: 10px 12px">
        <div class="col" style="gap: 2px; min-width: 0">
          <div class="row"><component :is="icon(s.kind)" :size="15" :style="{ color: s.kind === 'manual' ? 'var(--accent)' : 'var(--faint)' }" /><b class="small">{{ date(s.at) }}</b>
            <span class="badge" :class="{ accent: s.kind === 'manual' }">{{ label(s.kind) }}</span>
            <span v-if="s.with_data" class="badge ok">{{ t('avec données') }}</span></div>
          <span class="tiny muted">{{ s.reason }}<span v-if="s.kind !== 'manual'"> · {{ t('supprimée {d}', { d: date(s.at + d.keep_days * 86400) }) }}</span></span>
        </div>
        <div class="row">
          <button class="btn sm" @click="dlg = { s, config: true, data: false }"><Undo2 :size="14" />{{ t('Restaurer') }}</button>
          <button class="btn sm icon danger" :title="t('Supprimer')" @click="del(s)"><Trash2 :size="14" /></button>
        </div>
      </div>

      <Modal v-if="dlg" :title="t('Revenir à la version du {d}', { d: date(dlg.s.at) })" width="min(480px,96vw)" @close="dlg = null">
        <label class="check"><input type="checkbox" v-model="dlg.config" />{{ t('Configuration et version de l’appli') }}</label>
        <label class="check" :class="{ faint: !dlg.s.with_data }"><input type="checkbox" v-model="dlg.data" :disabled="!dlg.s.with_data" />{{ t('Données de l’appli (remplace les données actuelles)') }}</label>
        <div class="tiny muted">{{ t('L’état actuel est gardé en version avant la restauration : vous pouvez revenir en arrière.') }}</div>
        <div class="row end"><button class="btn primary" :disabled="!dlg.config && !dlg.data" @click="restore">{{ t('Restaurer') }}</button></div>
      </Modal>
    </section>
  </div>
</template>

<script setup>
import { onMounted, ref } from 'vue'
import { Archive, History, Undo2, Trash2, Save, Wrench, ArrowUpCircle } from 'lucide-vue-next'
import Modal from '../components/Modal.vue'
import { api, bytes, date } from '../api'
import { toast, toastError, pollJobsSoon, waitJob } from '../store'
import { t } from '../i18n'

const props = defineProps({ app: String })
const d = ref({ items: [], keep_days: 30 })
const busy = ref(false)
const dlg = ref(null)
const label = (k) => ({ manual: t('sauvegarde'), change: t('modification'), update: t('avant mise à jour') })[k] || k
const icon = (k) => ({ manual: Save, change: Wrench, update: ArrowUpCircle })[k] || History
async function load() { try { d.value = await api.get(`/apps/${props.app}/snapshots`) } catch (e) { toastError(e) } }
async function setAuto(b) { try { await api.put(`/apps/${props.app}/autoupdate`, b); load() } catch (e) { toastError(e) } }
async function backup() {
  busy.value = true
  try { const r = await api.post(`/apps/${props.app}/snapshots`, { data: true }); pollJobsSoon(); await waitJob(r.job); toast(t('Sauvegarde terminée'), 'success'); load() } catch (e) { toastError(e) } finally { busy.value = false }
}
async function restore() {
  const x = dlg.value
  dlg.value = null
  try { const r = await api.post(`/apps/${props.app}/snapshots/${x.s.id}/restore`, { config: x.config, data: x.data }); pollJobsSoon(); await waitJob(r.job); toast(t('Version restaurée'), 'success'); load() } catch (e) { toastError(e); load() }
}
async function del(s) {
  if (!confirm(t('Supprimer cette version ?'))) return
  try { await api.del(`/apps/${props.app}/snapshots/${s.id}`); load() } catch (e) { toastError(e) }
}
onMounted(load)
</script>

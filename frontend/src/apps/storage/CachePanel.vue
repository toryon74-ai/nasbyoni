<template>
  <div class="col" style="gap: 14px">
    <div class="toolbar"><h2>{{ t('Cache') }}</h2><div class="grow"></div><button class="btn sm" @click="load"><RefreshCw :size="14" />{{ t('Actualiser') }}</button></div>

    <!-- RAM -->
    <div class="card col">
      <div class="row"><MemoryStick :size="20" /><h3>{{ t('Cache en mémoire vive (RAM)') }}</h3></div>
      <div class="tiny muted">{{ t('Linux garde déjà en RAM les fichiers lus récemment. Ici, vous choisissez combien d’écritures peuvent attendre en RAM avant d’être écrites sur les disques, la lecture anticipée et le cache des RAID 5/6.') }}</div>
      <div v-if="ram" class="cards">
        <div class="card stat"><span class="k">{{ t('Cache de lecture actuel') }}</span><span class="v">{{ bytes(ram.page_cache) }}</span><span class="tiny faint">{{ t('sur {n} de RAM', { n: bytes(ram.mem_total) }) }}</span></div>
        <div class="card stat"><span class="k">{{ t('Écritures en attente') }}</span><span class="v">{{ bytes(ram.dirty + ram.writeback) }}</span></div>
        <div class="card stat"><span class="k">{{ t('Cache RAID 5/6') }}</span><span class="v">{{ bytes(ram.stripe_cache_ram) }}</span></div>
      </div>
      <div v-if="ram" class="options">
        <button v-for="p in profiles" :key="p.id" class="card hover opt" :class="{ sel: ram.config.profile === p.id }" @click="ram.config.profile = p.id">
          <b>{{ t(p.label) }}</b><span class="tiny muted">{{ t(p.note) }}</span>
        </button>
      </div>
      <div v-if="ram" class="form cols-2">
        <div class="field"><label>{{ t('Lecture anticipée') }} : {{ ram.config.readahead_kb }} Ko</label><input type="range" min="128" max="16384" step="128" v-model.number="ram.config.readahead_kb" /></div>
        <div class="field"><label>{{ t('Cache de bandes RAID 5/6') }} : {{ ram.config.stripe_cache }}</label><input type="range" min="256" max="32768" step="256" v-model.number="ram.config.stripe_cache" /></div>
      </div>
      <div v-if="ram && ram.config.profile === 'performance'" class="notice warn small"><AlertTriangle :size="16" />{{ t('En cas de coupure de courant, les écritures encore en RAM sont perdues. Conseillé seulement avec un onduleur.') }}</div>
      <div class="row"><div class="grow"></div><button class="btn primary sm" @click="saveRam">{{ t('Appliquer') }}</button></div>
    </div>

    <!-- SSD -->
    <div class="card col">
      <div class="row"><Zap :size="20" /><h3>{{ t('Cache SSD (disque tampon)') }}</h3></div>
      <div class="tiny muted">{{ t('Un SSD placé devant un volume de disques durs garde les données les plus utilisées. Avec 2 SSD, ils sont mis en miroir pour ne rien perdre si l’un d’eux tombe en panne.') }}</div>
      <div v-for="p in pools" :key="p.name" class="member col" style="align-items: stretch; gap: 8px">
        <div class="row between wrap">
          <div class="row"><Database :size="16" /><b>{{ p.name }}</b><span class="badge">{{ p.kind === 'raid' ? 'RAID ' + p.level : p.kind }}</span></div>
          <div v-if="!p.lvm" class="tiny faint">{{ t('Volume créé sans LVM : cache impossible') }}</div>
          <button v-else-if="!p.cache" class="btn sm primary" :disabled="!ssds.length" @click="dlg = { pool: p, devices: [], mode: 'writethrough', size_gb: 0 }"><Plus :size="14" />{{ t('Ajouter un cache SSD') }}</button>
          <button v-else class="btn sm danger" @click="removeCache(p)"><Trash2 :size="14" />{{ t('Retirer le cache') }}</button>
        </div>
        <div v-if="p.cache" class="cards">
          <div class="card stat"><span class="k">{{ t('Mode') }}</span><span class="v small">{{ p.cache.mode === 'writeback' ? t('Lecture + écriture') : t('Lecture seule') }}</span><span class="tiny faint mono">{{ (p.cache.devices || []).join(', ') }}</span></div>
          <template v-if="p.cache_stats">
            <div class="card stat"><span class="k">{{ t('Remplissage') }}</span><span class="v">{{ Math.round(p.cache_stats.used_pct) }} %</span></div>
            <div class="card stat"><span class="k">{{ t('Lectures servies par le SSD') }}</span><span class="v">{{ Math.round(p.cache_stats.read_hit_pct) }} %</span></div>
            <div class="card stat"><span class="k">{{ t('Écritures absorbées') }}</span><span class="v">{{ Math.round(p.cache_stats.write_hit_pct) }} %</span></div>
          </template>
        </div>
      </div>
      <div v-if="!pools.length" class="tiny faint">{{ t('Créez d’abord un volume.') }}</div>
      <div v-if="pools.length && !ssds.length" class="tiny warn-text">{{ t('Aucun SSD libre : branchez un SSD (SATA ou NVMe) pour l’utiliser comme cache.') }}</div>
    </div>

    <Modal v-if="dlg" :title="t('Cache SSD pour « {n} »', { n: dlg.pool.name })" @close="dlg = null">
      <div class="field"><label>{{ t('SSD à utiliser (1 ou 2)') }}</label>
        <label v-for="d in ssds" :key="d.path" class="check"><input type="checkbox" :value="d.path" v-model="dlg.devices" :disabled="dlg.devices.length >= 2 && !dlg.devices.includes(d.path)" />{{ d.model }} <span class="mono tiny muted">{{ d.path }} · {{ bytes(d.size) }} · {{ d.kind.toUpperCase() }}</span></label>
      </div>
      <div class="field"><label>{{ t('Mode') }}</label>
        <div class="options small-opts">
          <button class="card hover opt" :class="{ sel: dlg.mode === 'writethrough' }" @click="dlg.mode = 'writethrough'"><b>{{ t('Lecture seule') }}</b><span class="tiny muted">{{ t('Sans risque : si le SSD casse, rien n’est perdu.') }}</span></button>
          <button class="card hover opt" :class="{ sel: dlg.mode === 'writeback' }" @click="dlg.mode = 'writeback'"><b>{{ t('Lecture + écriture') }}</b><span class="tiny muted">{{ t('Plus rapide. Utilisez 2 SSD en miroir pour ne pas risquer de perte.') }}</span></button>
        </div>
      </div>
      <div class="field"><label>{{ t('Taille du cache en Go (0 = tout le SSD)') }}</label><input class="input" type="number" min="0" v-model.number="dlg.size_gb" /></div>
      <div v-if="dlg.mode === 'writeback' && dlg.devices.length < 2" class="notice warn small"><AlertTriangle :size="16" />{{ t('Avec un seul SSD en écriture, une panne du SSD peut faire perdre les dernières écritures.') }}</div>
      <div class="notice danger small"><AlertTriangle :size="16" />{{ t('Le contenu des SSD choisis sera effacé.') }}</div>
      <template #footer>
        <button class="btn" @click="dlg = null">{{ t('Annuler') }}</button>
        <button class="btn primary" :disabled="!dlg.devices.length" @click="addCache">{{ t('Activer le cache') }}</button>
      </template>
    </Modal>
  </div>
</template>

<script setup>
import { computed, onMounted, ref } from 'vue'
import { RefreshCw, MemoryStick, Zap, Database, Plus, Trash2, AlertTriangle } from 'lucide-vue-next'
import { api, bytes } from '../../api'
import { toast, toastError, pollJobsSoon } from '../../store'
import { t } from '../../i18n'
import Modal from '../../components/Modal.vue'

const props = defineProps({ pools: Array, disks: Array })
const emit = defineEmits(['reload'])
const ram = ref(null)
const dlg = ref(null)
const profiles = [
  { id: 'prudent', label: 'Prudent', note: 'Écrit vite sur les disques. Idéal sans onduleur.' },
  { id: 'equilibre', label: 'Équilibré', note: 'Bon compromis (par défaut).' },
  { id: 'performance', label: 'Performance', note: 'Beaucoup d’écritures gardées en RAM : transferts plus rapides.' },
]
const ssds = computed(() => (props.disks || []).filter((d) => !d.system && !d.pool && !d.rotational))
const pools = computed(() => (props.pools || []).filter((p) => p.kind !== 'system'))

async function load() {
  try { ram.value = await api.get('/storage/ramcache') } catch (e) { toastError(e) }
  emit('reload')
}
async function saveRam() {
  try { await api.put('/storage/ramcache', ram.value.config); toast(t('Réglages du cache RAM appliqués'), 'success'); load() } catch (e) { toastError(e) }
}
async function addCache() {
  try {
    await api.post(`/storage/pools/${dlg.value.pool.name}/cache`, { devices: dlg.value.devices, mode: dlg.value.mode, size_gb: dlg.value.size_gb || 0 })
    toast(t('Activation du cache lancée'), 'success'); pollJobsSoon(); dlg.value = null
  } catch (e) { toastError(e) }
}
async function removeCache(p) {
  if (!confirm(t('Retirer le cache SSD de « {n} » ? Les écritures en attente sont d’abord recopiées sur les disques.', { n: p.name }))) return
  try { await api.del(`/storage/pools/${p.name}/cache`); toast(t('Retrait du cache lancé'), 'success'); pollJobsSoon() } catch (e) { toastError(e) }
}
onMounted(load)
</script>

<style scoped>
.member { display: flex; padding: 10px 12px; border-radius: 10px; background: var(--panel); border: 1px solid var(--border); }
.options { display: grid; grid-template-columns: repeat(auto-fill, minmax(200px, 1fr)); gap: 10px; }
.small-opts { grid-template-columns: repeat(auto-fill, minmax(180px, 1fr)); }
.opt { display: flex; flex-direction: column; gap: 6px; text-align: left; font: inherit; color: inherit; }
.sel { border-color: var(--accent) !important; background: color-mix(in srgb, var(--accent) 14%, transparent) !important; }
input[type='range'] { width: 100%; accent-color: var(--accent); }
</style>

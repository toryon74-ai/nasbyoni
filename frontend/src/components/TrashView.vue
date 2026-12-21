<template>
  <div class="col" style="gap: 12px">
    <div class="row between wrap">
      <div>
        <h3 style="margin: 0">{{ t('Corbeille') }}</h3>
        <div class="tiny muted">{{ t('Ce qui est supprimé dans un dossier partagé (SMB, Mac, Windows ou ici) reste récupérable {d} jours, puis part définitivement.', { d: data.days }) }}</div>
      </div>
      <div class="row">
        <input class="input" style="width: 200px" v-model="q" :placeholder="t('Rechercher…')" />
        <button class="btn sm icon" @click="load"><RefreshCw :size="14" /></button>
        <template v-if="data.admin">
          <select class="select" style="width: auto" v-model.number="days" @change="saveDays">
            <option v-for="d in [7, 14, 30, 60, 90, 180]" :key="d" :value="d">{{ t('{d} jours', { d }) }}</option>
          </select>
          <button class="btn sm danger" :disabled="!data.items.length" @click="empty()"><Trash2 :size="14" />{{ t('Vider la corbeille') }}</button>
        </template>
      </div>
    </div>
    <div v-if="loading" class="row"><span class="spinner"></span></div>
    <div v-else-if="!data.items.length" class="empty"><Trash2 :size="44" />{{ t('La corbeille est vide') }}</div>
    <template v-else>
      <div class="tiny muted">{{ t('{n} fichier(s) · {s}', { n: data.items.length, s: bytes(data.total) }) }}<span v-if="data.truncated"> · {{ t('liste limitée aux 5000 plus récents') }}</span></div>
      <div v-for="g in groups" :key="g.key" class="card col" style="gap: 4px; padding: 10px 12px">
        <div class="row between wrap">
          <div class="row" style="min-width: 0"><Folder :size="16" style="color: var(--accent)" /><b class="ellipsis">{{ g.share }}/{{ g.dir || '' }}</b>
            <span v-if="data.admin" class="badge">{{ g.user }}</span></div>
          <div class="row" v-if="g.dir">
            <button class="btn sm" @click="restore(g, g.dir)"><Undo2 :size="14" />{{ t('Restaurer le dossier') }}</button>
          </div>
        </div>
        <div v-for="i in g.items" :key="i.rel" class="row between trow">
          <div class="row" style="min-width: 0"><FileIcon :size="15" class="faint" /><span class="ellipsis">{{ base(i.rel) }}</span></div>
          <div class="row">
            <span class="tiny faint">{{ bytes(i.size) }} · {{ t('supprimé {d}', { d: date(i.deleted_at) }) }} · {{ t('encore {n} j', { n: left(i) }) }}</span>
            <button class="btn sm" @click="restore(i, i.rel)"><Undo2 :size="14" />{{ t('Restaurer') }}</button>
            <button class="btn sm icon danger" :title="t('Supprimer définitivement')" @click="del(i)"><X :size="14" /></button>
          </div>
        </div>
      </div>
    </template>
  </div>
</template>

<script setup>
import { computed, onMounted, ref } from 'vue'
import { RefreshCw, Trash2, Folder, File as FileIcon, Undo2, X } from 'lucide-vue-next'
import { api, bytes, date } from '../api'
import { toast, toastError } from '../store'
import { t } from '../i18n'

const emit = defineEmits(['restored'])
const data = ref({ items: [], days: 30, total: 0 })
const loading = ref(true)
const q = ref('')
const days = ref(30)
const base = (r) => r.split('/').pop()
const left = (i) => Math.max(0, Math.ceil((i.purge_at - Date.now() / 1000) / 86400))

const groups = computed(() => {
  const m = new Map()
  const s = q.value.toLowerCase()
  for (const i of data.value.items) {
    if (s && !i.rel.toLowerCase().includes(s)) continue
    const dir = i.rel.includes('/') ? i.rel.slice(0, i.rel.lastIndexOf('/')) : ''
    const key = i.share + '|' + i.user + '|' + dir
    if (!m.has(key)) m.set(key, { key, share: i.share, user: i.user, dir, items: [] })
    m.get(key).items.push(i)
  }
  return [...m.values()]
})

async function load() {
  loading.value = true
  try { data.value = await api.get('/trash'); days.value = data.value.days } catch (e) { toastError(e) } finally { loading.value = false }
}
async function restore(i, rel) {
  try { const r = await api.post('/trash/restore', { share: i.share, user: i.user, rel }); toast(t('Restauré dans {p}', { p: r.path }), 'success'); emit('restored'); load() } catch (e) { toastError(e) }
}
async function del(i) {
  if (!confirm(t('Supprimer définitivement « {n} » ?', { n: base(i.rel) }))) return
  try { await api.post('/trash/delete', { share: i.share, user: i.user, rel: i.rel }); load() } catch (e) { toastError(e) }
}
async function empty() {
  if (!confirm(t('Vider la corbeille de tous les partages ? Tout sera supprimé définitivement, pour tous les utilisateurs.'))) return
  try { await api.post('/trash/empty', {}); toast(t('Corbeille vidée'), 'success'); load() } catch (e) { toastError(e) }
}
async function saveDays() {
  try { await api.put('/trash/config', { days: days.value }); toast(t('Durée enregistrée'), 'success'); load() } catch (e) { toastError(e) }
}
onMounted(load)
</script>

<style scoped>
.trow { padding: 4px 0 4px 24px; border-top: 1px solid var(--border); }
</style>

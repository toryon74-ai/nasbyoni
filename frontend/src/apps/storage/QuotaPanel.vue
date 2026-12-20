<template>
  <div class="col" style="gap: 14px">
    <div class="toolbar"><h2>{{ t('Quotas d’espace') }}</h2><div class="grow"></div>
      <select v-if="q && q.volumes.length > 1" class="select sm" style="width: auto" v-model="vol" @change="load"><option v-for="v in q.volumes" :key="v.name" :value="v.name">{{ v.name }}</option></select>
      <button class="btn sm" @click="load"><RefreshCw :size="14" />{{ t('Actualiser') }}</button>
    </div>
    <template v-if="q">
      <div v-if="!q.enabled" class="notice warn small">
        <AlertTriangle :size="16" />
        <div style="flex: 1">{{ t('Les quotas ne sont pas actifs sur ce volume.') }}
          <span v-if="q.fs !== 'ext4' && q.fs !== 'xfs'"> {{ t('Ils nécessitent un volume ext4 ou XFS.') }}</span>
        </div>
        <button v-if="q.volume !== 'DATA' && (q.fs === 'ext4' || q.fs === 'xfs')" class="btn sm primary" @click="enable">{{ t('Activer') }}</button>
      </div>
      <div class="card col">
        <div class="row"><Users :size="18" /><h3>{{ t('Par utilisateur') }}</h3></div>
        <div class="tiny muted">{{ t('Espace maximum que chaque utilisateur peut occuper sur ce volume, tous dossiers confondus.') }}</div>
        <QuotaTable :rows="q.users" name-key="username" :disabled="!q.enabled" @set="(r, b) => setQ('/quotas/user', { volume: q.volume, username: r.username, limit_bytes: b })" />
      </div>
      <div class="card col">
        <div class="row"><FolderTree :size="18" /><h3>{{ t('Par dossier partagé') }}</h3></div>
        <div class="tiny muted">{{ t('Taille maximum d’un partage, quel que soit l’utilisateur qui y écrit.') }}</div>
        <QuotaTable :rows="q.shares" name-key="name" :disabled="!q.enabled" @set="(r, b) => setQ('/quotas/share', { share: r.name, limit_bytes: b })" />
        <div v-if="!q.shares.length" class="tiny faint">{{ t('Aucun partage sur ce volume.') }}</div>
      </div>
    </template>
  </div>
</template>

<script setup>
import { defineComponent, h, onMounted, ref } from 'vue'
import { RefreshCw, AlertTriangle, Users, FolderTree } from 'lucide-vue-next'
import { api, bytes } from '../../api'
import { toast, toastError, pollJobsSoon } from '../../store'
import { t } from '../../i18n'

const q = ref(null)
const vol = ref('')

const QuotaTable = defineComponent({
  props: { rows: Array, nameKey: String, disabled: Boolean },
  emits: ['set'],
  setup(p, { emit }) {
    const edit = ref({})
    return () => h('div', { class: 'table-wrap' }, h('table', { class: 'table small' }, [
      h('thead', h('tr', [h('th', t('Nom')), h('th', t('Utilisé')), h('th', t('Limite')), h('th', { style: 'width:30%' }, ''), h('th', '')])),
      h('tbody', p.rows.map((r) => {
        const k = r[p.nameKey]
        const pct = r.limit ? Math.min(100, Math.round((r.used / r.limit) * 100)) : 0
        if (edit.value[k] === undefined) edit.value[k] = r.limit ? Math.round(r.limit / 1e9) : 0
        return h('tr', { key: k }, [
          h('td', h('b', k)),
          h('td', bytes(r.used)),
          h('td', r.limit ? bytes(r.limit) : t('Illimité')),
          h('td', r.limit ? h('div', { class: ['progress', pct > 80 ? 'warn' : '', pct > 95 ? 'danger' : ''] }, h('div', { style: { width: pct + '%' } })) : null),
          h('td', { class: 'actions' }, h('div', { class: 'row', style: 'gap:6px;justify-content:flex-end' }, [
            h('input', { class: 'input sm', type: 'number', min: 0, style: 'width:90px', disabled: p.disabled, value: edit.value[k], onInput: (e) => (edit.value[k] = +e.target.value) }),
            h('span', { class: 'tiny muted' }, t('Go (0 = illimité)')),
            h('button', { class: 'btn sm primary', disabled: p.disabled, onClick: () => emit('set', r, Math.round((edit.value[k] || 0) * 1e9)) }, t('Appliquer')),
          ])),
        ])
      })),
    ]))
  },
})

async function load() {
  try { q.value = await api.get('/quotas' + (vol.value ? `?volume=${encodeURIComponent(vol.value)}` : '')); vol.value = q.value.volume } catch (e) { toastError(e) }
}
async function setQ(url, body) {
  try { await api.put(url, body); toast(t('Quota appliqué'), 'success'); load() } catch (e) { toastError(e) }
}
async function enable() {
  if (!confirm(t('Le volume sera démonté quelques secondes. Arrêtez les apps et VM qui l’utilisent. Continuer ?'))) return
  try { await api.post('/quotas/enable', { volume: q.value.volume }); toast(t('Activation des quotas lancée'), 'success'); pollJobsSoon() } catch (e) { toastError(e) }
}
onMounted(load)
</script>

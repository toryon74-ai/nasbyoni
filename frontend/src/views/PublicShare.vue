<template>
  <div class="pub">
    <div class="pcard glass">
      <div class="row" style="gap: 10px"><img src="/favicon.svg" width="30" height="30" alt="" /><div><b>{{ info.host || 'nasbyoni' }}</b><div class="tiny muted">{{ t('Partage public') }}</div></div></div>
      <div v-if="err" class="card col"><AlertTriangle :size="22" /><b>{{ err }}</b></div>
      <template v-else-if="info.name">
        <h2 class="ellipsis" style="margin: 4px 0 0">{{ info.name }}</h2>
        <div v-if="info.expires_at" class="tiny muted">{{ t('Disponible jusqu’au {d}', { d: date(info.expires_at) }) }}</div>
        <form v-if="info.locked" class="col" style="gap: 10px" @submit.prevent="unlock">
          <span class="small muted"><Lock :size="14" /> {{ t('Ce partage est protégé par un mot de passe.') }}</span>
          <input class="input" type="password" v-model="pw" :placeholder="t('Mot de passe')" autofocus />
          <button class="btn primary" :disabled="!pw">{{ t('Ouvrir') }}</button>
        </form>
        <template v-else-if="!info.dir">
          <div class="small muted">{{ bytes(info.size) }}</div>
          <a class="btn primary" :href="dl('')"><Download :size="16" />{{ t('Télécharger') }}</a>
        </template>
        <template v-else>
          <div class="row crumbs">
            <button class="btn sm ghost" @click="open('')">{{ info.name }}</button>
            <template v-for="(c, i) in crumbs" :key="i"><span class="faint">›</span><button class="btn sm ghost" @click="open(c.p)">{{ c.n }}</button></template>
          </div>
          <div v-if="!info.items.length" class="muted small">{{ t('Dossier vide') }}</div>
          <div class="list">
            <component :is="e.dir ? 'button' : 'a'" v-for="e in info.items" :key="e.name" class="it" :href="e.dir ? undefined : dl(join(e.name))" @click="e.dir && open(join(e.name))">
              <component :is="e.dir ? Folder : FileIcon" :size="18" :style="{ color: e.dir ? 'var(--accent)' : 'var(--faint)' }" />
              <span class="ellipsis grow">{{ e.name }}</span>
              <span class="tiny faint">{{ e.dir ? '' : bytes(e.size) }}</span>
              <Download v-if="!e.dir" :size="15" class="faint" />
            </component>
          </div>
        </template>
      </template>
      <div v-else class="row"><span class="spinner"></span></div>
    </div>
  </div>
</template>

<script setup>
import { computed, onMounted, ref } from 'vue'
import { Download, Folder, File as FileIcon, Lock, AlertTriangle } from 'lucide-vue-next'
import { bytes, date } from '../api'
import { t } from '../i18n'

const id = location.pathname.split('/')[2] || ''
const info = ref({})
const err = ref('')
const pw = ref('')
const key = ref(sessionStorage.getItem('nbk_' + id) || '')
const sub = ref('')
const crumbs = computed(() => {
  const parts = (info.value.path || '').split('/').filter(Boolean)
  return parts.map((n, i) => ({ n, p: parts.slice(0, i + 1).join('/') }))
})
const join = (n) => (info.value.path ? info.value.path + '/' : '') + n
const dl = (p) => `/api/public/s/${id}/dl?k=${encodeURIComponent(key.value)}&p=${encodeURIComponent(p)}`

async function call(url, opts) {
  const r = await fetch(url, opts)
  const j = await r.json().catch(() => ({}))
  if (!r.ok) throw new Error(j.error || 'HTTP ' + r.status)
  return j
}
async function open(p) {
  sub.value = p
  try { info.value = await call(`/api/public/s/${id}?k=${encodeURIComponent(key.value)}&p=${encodeURIComponent(p)}`); err.value = '' } catch (e) { err.value = e.message }
}
async function unlock() {
  try {
    const r = await call(`/api/public/s/${id}/unlock`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ password: pw.value }) })
    key.value = r.k
    sessionStorage.setItem('nbk_' + id, r.k)
    open('')
  } catch (e) { alert(e.message) }
}
onMounted(() => open(''))
</script>

<style scoped>
.pub { min-height: 100%; display: flex; align-items: center; justify-content: center; padding: 20px; }
.pcard { width: min(560px, 100%); padding: 24px; border-radius: 22px; display: flex; flex-direction: column; gap: 14px; }
.crumbs { flex-wrap: wrap; gap: 2px; }
.list { display: flex; flex-direction: column; gap: 2px; max-height: 60vh; overflow: auto; }
.it { display: flex; align-items: center; gap: 10px; padding: 9px 10px; border-radius: 10px; color: var(--text); text-decoration: none; background: none; border: none; font: inherit; text-align: left; cursor: pointer; }
.it:hover { background: var(--panel); }
</style>

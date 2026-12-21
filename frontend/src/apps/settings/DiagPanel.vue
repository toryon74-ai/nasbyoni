<template>
  <div class="col" style="gap: 14px">
    <div class="row between wrap">
      <div>
        <h3 style="margin: 0">{{ t('Diagnostic du NAS') }}</h3>
        <div class="tiny muted">{{ t('Vérifie le réseau, les services, les disques, l’espace libre et l’heure.') }}</div>
      </div>
      <button class="btn sm" :disabled="loading" @click="load"><RefreshCw :size="14" :class="{ spin: loading }" />{{ t('Relancer') }}</button>
    </div>
    <div v-if="d" class="card row summary" :class="d.errors ? 'bad' : d.warnings ? 'mid' : 'good'">
      <component :is="d.errors ? XCircle : d.warnings ? AlertTriangle : CheckCircle2" :size="30" />
      <div class="col" style="gap: 2px">
        <b>{{ d.errors ? t('{n} problème(s) à corriger', { n: d.errors }) : d.warnings ? t('Tout marche, {n} point(s) à surveiller', { n: d.warnings }) : t('Tout fonctionne') }}</b>
        <span class="tiny muted">{{ t('Vérifié {d}', { d: date(d.at) }) }}</span>
      </div>
    </div>
    <div v-if="!d && loading" class="row"><span class="spinner"></span>{{ t('Vérification en cours…') }}</div>
    <div v-for="g in groups" :key="g.name" class="card col" style="gap: 2px; padding: 8px 12px">
      <h4 style="margin: 4px 0 6px">{{ t(g.name) }}</h4>
      <div v-for="i in g.items" :key="i.label" class="row between drow">
        <div class="row" style="min-width: 0">
          <component :is="{ ok: CheckCircle2, warn: AlertTriangle, error: XCircle }[i.status]" :size="17" :class="'st-' + i.status" />
          <div class="col" style="gap: 0; min-width: 0"><span class="small">{{ t(i.label) }}</span><span class="tiny muted">{{ i.detail }}</span></div>
        </div>
        <button v-if="i.fix" class="btn sm" :disabled="busy === i.fix" @click="fix(i)"><span v-if="busy === i.fix" class="spinner"></span><Wrench v-else :size="14" />{{ i.fix === 'update' ? t('Mettre à jour') : t('Réparer') }}</button>
      </div>
    </div>
  </div>
</template>

<script setup>
import { computed, onMounted, ref } from 'vue'
import { RefreshCw, CheckCircle2, AlertTriangle, XCircle, Wrench } from 'lucide-vue-next'
import { api, date } from '../../api'
import { toast, toastError } from '../../store'
import { t } from '../../i18n'

const emit = defineEmits(['goto'])
const d = ref(null)
const loading = ref(false)
const busy = ref('')
const groups = computed(() => {
  const m = new Map()
  for (const i of d.value?.items || []) {
    if (!m.has(i.group)) m.set(i.group, [])
    m.get(i.group).push(i)
  }
  return [...m].map(([name, items]) => ({ name, items }))
})
async function load() {
  loading.value = true
  try { d.value = await api.get('/system/diagnostic') } catch (e) { toastError(e) } finally { loading.value = false }
}
async function fix(i) {
  if (i.fix === 'update') return emit('goto', 'update')
  busy.value = i.fix
  try { const r = await api.post('/system/diagnostic/fix', { fix: i.fix }); toast(r.message, 'success'); await load() } catch (e) { toastError(e) } finally { busy.value = '' }
}
onMounted(load)
</script>

<style scoped>
.summary { gap: 14px; padding: 14px 16px; }
.summary.good { color: var(--ok); }
.summary.mid { color: var(--warn); }
.summary.bad { color: var(--danger); }
.summary b { color: var(--text); }
.drow { padding: 7px 0; border-top: 1px solid var(--border); gap: 10px; }
.drow:first-of-type { border-top: none; }
.st-ok { color: var(--ok); flex: none; }
.st-warn { color: var(--warn); flex: none; }
.st-error { color: var(--danger); flex: none; }
.spin { animation: spin 1s linear infinite; }
@keyframes spin { to { transform: rotate(360deg); } }
</style>

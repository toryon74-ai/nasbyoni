<template>
  <div class="col" style="gap: 14px">
    <div class="toolbar"><h2>{{ t('Veille et planning') }}</h2><div class="grow"></div><button class="btn sm" @click="load"><RefreshCw :size="14" />{{ t('Actualiser') }}</button></div>
    <template v-if="c">
      <div class="card col">
        <div class="row"><Moon :size="20" /><h3>{{ t('Mise en veille des disques durs') }}</h3></div>
        <div class="tiny muted">{{ t('Un disque inactif s’arrête de tourner : moins de bruit, de chaleur et de consommation. Il redémarre tout seul au premier accès (quelques secondes).') }}</div>
        <div class="field" style="max-width: 320px"><label>{{ t('Par défaut pour tous les disques durs') }}</label>
          <select class="select" v-model.number="c.default_spindown"><option v-for="o in delays" :key="o" :value="o">{{ delayLabel(o) }}</option></select>
        </div>
        <div class="table-wrap">
          <table class="table small">
            <thead><tr><th>{{ t('Disque') }}</th><th>{{ t('État') }}</th><th>{{ t('Veille après') }}</th><th></th></tr></thead>
            <tbody>
              <tr v-for="d in disks" :key="d.path">
                <td><b>{{ d.model }}</b> <span class="mono tiny muted">{{ d.path }}</span></td>
                <td><span class="badge" :class="stateClass(d.state)">{{ stateLabel(d) }}</span></td>
                <td>
                  <select v-if="d.rotational && !d.system" class="select sm" :value="c.spindown[d.key] ?? -1" @change="setDisk(d, +$event.target.value)">
                    <option :value="-1">{{ t('Par défaut') }} ({{ delayLabel(c.default_spindown) }})</option>
                    <option v-for="o in delays" :key="o" :value="o">{{ delayLabel(o) }}</option>
                  </select>
                  <span v-else class="tiny faint">{{ d.system ? t('disque système') : t('SSD : pas de veille nécessaire') }}</span>
                </td>
                <td class="actions"><button v-if="d.rotational && !d.system" class="btn sm" @click="sleepNow(d)"><Moon :size="14" />{{ t('Endormir') }}</button></td>
              </tr>
            </tbody>
          </table>
        </div>
      </div>

      <div class="card col">
        <div class="row"><CalendarClock :size="20" /><h3>{{ t('Plage de veille forcée') }}</h3></div>
        <div class="tiny muted">{{ t('Pendant cette plage, les disques sans activité depuis 5 minutes sont endormis aussitôt (pratique la nuit).') }}</div>
        <WindowEdit v-model="c.night" />
      </div>

      <div class="card col">
        <div class="row"><Power :size="20" /><h3>{{ t('Extinction et rallumage automatiques du NAS') }}</h3></div>
        <div class="tiny muted">{{ t('Le NAS s’éteint à l’heure de début et se rallume tout seul à l’heure de fin (horloge de la carte mère). L’extinction est repoussée si une tâche est en cours.') }}</div>
        <div v-if="!rtc" class="notice warn small"><AlertTriangle :size="16" />{{ t('Réveil par horloge non détecté sur cette machine : le NAS s’éteindra mais devra être rallumé à la main.') }}</div>
        <WindowEdit v-model="c.schedule" :labels="[t('Extinction à'), t('Rallumage à')]" />
      </div>
      <div class="row"><div class="grow"></div><button class="btn primary" @click="save">{{ t('Enregistrer') }}</button></div>
    </template>
  </div>
</template>

<script setup>
import { defineComponent, h, onMounted, ref } from 'vue'
import { RefreshCw, Moon, CalendarClock, Power, AlertTriangle } from 'lucide-vue-next'
import { api } from '../../api'
import { toast, toastError } from '../../store'
import { t } from '../../i18n'

const c = ref(null)
const disks = ref([])
const rtc = ref(true)
const delays = [0, 5, 10, 15, 20, 30, 60, 120, 180, 330]
const delayLabel = (m) => (m === 0 ? t('Jamais') : m < 60 ? t('{n} min', { n: m }) : t('{n} h', { n: Math.round(m / 60 * 10) / 10 }))
const stateLabel = (d) => ({ standby: t('En veille'), idle: t('Au repos'), active: t('Actif'), ssd: 'SSD' })[d.state] || '—'
const stateClass = (s) => (s === 'standby' ? 'info' : s === 'active' || s === 'idle' ? 'ok' : '')

const days = ['Lun', 'Mar', 'Mer', 'Jeu', 'Ven', 'Sam', 'Dim']
const WindowEdit = defineComponent({
  props: { modelValue: Object, labels: Array },
  setup(p) {
    return () => {
      const w = p.modelValue
      const toggle = (i) => { const s = new Set(w.days); s.has(i) ? s.delete(i) : s.add(i); w.days = [...s].sort() }
      return h('div', { class: 'col', style: 'gap:10px' }, [
        h('label', { class: 'check' }, [h('input', { type: 'checkbox', checked: w.enabled, onChange: (e) => (w.enabled = e.target.checked) }), t('Activer')]),
        h('div', { class: 'form cols-2', style: w.enabled ? '' : 'opacity:.5' }, [
          h('div', { class: 'field' }, [h('label', (p.labels || [])[0] || t('De')), h('input', { class: 'input', type: 'time', value: w.from, onInput: (e) => (w.from = e.target.value) })]),
          h('div', { class: 'field' }, [h('label', (p.labels || [])[1] || t('À')), h('input', { class: 'input', type: 'time', value: w.to, onInput: (e) => (w.to = e.target.value) })]),
        ]),
        h('div', { class: 'row wrap', style: 'gap:6px' }, [
          h('span', { class: 'tiny muted' }, t('Jours (aucun = tous) :')),
          ...days.map((d, i) => h('button', { class: ['btn sm', w.days.includes(i) ? 'primary' : ''], onClick: () => toggle(i) }, t(d))),
        ]),
      ])
    }
  },
})

async function load() {
  try { const r = await api.get('/power'); c.value = r.config; disks.value = r.disks; rtc.value = r.rtc_wake } catch (e) { toastError(e) }
}
function setDisk(d, v) {
  if (v < 0) delete c.value.spindown[d.key]
  else c.value.spindown[d.key] = v
}
async function save() {
  try { await api.put('/power', c.value); toast(t('Réglages enregistrés'), 'success'); load() } catch (e) { toastError(e) }
}
async function sleepNow(d) {
  try { await api.post(`/power/disks/${d.name}/sleep`); toast(t('{d} mis en veille', { d: d.path }), 'success'); setTimeout(load, 1500) } catch (e) { toastError(e) }
}
onMounted(load)
</script>

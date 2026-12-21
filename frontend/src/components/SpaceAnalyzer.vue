<template>
  <div class="col" style="gap: 12px">
    <div class="row between wrap">
      <div>
        <h3 style="margin: 0">{{ t('Analyseur d’espace') }}</h3>
        <div class="tiny muted mono ellipsis">{{ data.path || path }}</div>
      </div>
      <div class="row">
        <button class="btn sm" :disabled="!data.parent || loading" @click="go(data.parent)"><ArrowUp :size="14" />{{ t('Remonter') }}</button>
        <button class="btn sm icon" :disabled="loading" @click="go(cur)"><RefreshCw :size="14" /></button>
      </div>
    </div>
    <div v-if="loading" class="card row"><span class="spinner"></span>{{ t('Calcul de la taille de chaque dossier… (peut prendre un moment sur un gros volume)') }}</div>
    <template v-else-if="data.items">
      <div class="row wrap" style="gap: 8px">
        <div class="card stat"><div class="tiny muted">{{ t('Taille de ce dossier') }}</div><b>{{ bytes(data.total) }}</b></div>
        <div v-if="data.disk?.size" class="card stat"><div class="tiny muted">{{ t('Libre sur le disque') }}</div><b>{{ bytes(data.disk.avail) }}</b> <span class="tiny faint">/ {{ bytes(data.disk.size) }}</span></div>
      </div>
      <div class="tmap card">
        <div v-for="(it, n) in top" :key="it.name + n" class="tcell" :style="{ flexGrow: Math.max(it.size, 1), background: color(n) }"
          :class="{ click: it.dir && it.path }" :title="it.name + ' — ' + bytes(it.size)" @click="it.dir && it.path && go(it.path)">
          <span class="ellipsis">{{ it.name }}</span><span class="tiny">{{ bytes(it.size) }}</span>
        </div>
      </div>
      <div class="col" style="gap: 2px">
        <div v-for="(it, n) in data.items" :key="it.name + n" class="urow" :class="{ click: it.dir && it.path }" @click="it.dir && it.path && go(it.path)">
          <component :is="it.dir ? Folder : FileIcon" :size="16" :style="{ color: it.dir ? color(n) : 'var(--faint)' }" />
          <span class="ellipsis name" :class="{ faint: it.special }">{{ it.name }}</span>
          <div class="bar"><div :style="{ width: pctOf(it) + '%', background: color(n) }"></div></div>
          <span class="tiny mono sz">{{ bytes(it.size) }}</span>
          <span class="tiny faint pc">{{ pctOf(it) }} %</span>
        </div>
      </div>
    </template>
  </div>
</template>

<script setup>
import { computed, onMounted, ref } from 'vue'
import { ArrowUp, RefreshCw, Folder, File as FileIcon } from 'lucide-vue-next'
import { api, bytes } from '../api'
import { toastError } from '../store'
import { t } from '../i18n'

const props = defineProps({ path: String })
const cur = ref(props.path)
const data = ref({})
const loading = ref(false)
const palette = ['#7c5cff', '#22c1ee', '#2fd18b', '#ffb547', '#ff6b8b', '#a78bfa', '#38bdf8', '#f97316', '#14b8a6', '#e879f9']
const color = (n) => palette[n % palette.length]
const pctOf = (it) => (data.value.total ? Math.round((it.size / data.value.total) * 1000) / 10 : 0)
const top = computed(() => (data.value.items || []).filter((i) => i.size > 0).slice(0, 14))

async function go(p) {
  cur.value = p
  loading.value = true
  try { data.value = await api.get('/files/usage?path=' + encodeURIComponent(p)) } catch (e) { toastError(e) } finally { loading.value = false }
}
onMounted(() => go(cur.value))
</script>

<style scoped>
.stat { padding: 10px 14px; min-width: 150px; }
.stat b { font-size: 18px; }
.tmap { display: flex; flex-wrap: wrap; gap: 3px; padding: 6px; height: 170px; align-content: stretch; }
.tcell { flex-basis: 60px; min-width: 0; border-radius: 8px; padding: 6px 8px; display: flex; flex-direction: column; justify-content: flex-end; color: #fff; font-size: 12.5px; overflow: hidden; opacity: 0.88; }
.tcell.click { cursor: pointer; }
.tcell:hover { opacity: 1; }
.urow { display: grid; grid-template-columns: 18px minmax(0, 1.4fr) minmax(60px, 2fr) 84px 50px; align-items: center; gap: 10px; padding: 6px 8px; border-radius: 8px; }
.urow.click { cursor: pointer; }
.urow:hover { background: var(--panel); }
.bar { height: 8px; border-radius: 6px; background: var(--panel-2); overflow: hidden; }
.bar div { height: 100%; border-radius: 6px; }
.sz { text-align: right; }
.pc { text-align: right; }
</style>

<template>
  <Teleport to="body">
    <div class="pv" tabindex="0" ref="root" @keydown="onKey">
      <header class="pvbar">
        <component :is="icon" :size="18" />
        <b class="ellipsis">{{ cur.name }}</b>
        <span class="tiny muted">{{ bytes(cur.size) }} · {{ idx + 1 }}/{{ items.length }}</span>
        <div style="flex: 1"></div>
        <button v-if="kind === 'img'" class="btn sm icon ghost" :title="t('Zoom')" @click="zoom = zoom === 1 ? 2 : 1"><ZoomIn :size="16" /></button>
        <button v-if="kind === 'img'" class="btn sm icon ghost" :title="t('Pivoter')" @click="rot = (rot + 90) % 360"><RotateCw :size="16" /></button>
        <button v-if="kind === 'text' && canEdit" class="btn sm" @click="$emit('edit', cur)"><PencilLine :size="14" />{{ t('Modifier') }}</button>
        <a class="btn sm" :href="downloadUrl(cur.path)" target="_blank"><Download :size="14" />{{ t('Télécharger') }}</a>
        <button class="btn sm icon ghost" @click="$emit('close')"><X :size="18" /></button>
      </header>
      <div class="pvbody" @click.self="$emit('close')">
        <button v-if="items.length > 1" class="nav-btn left" @click="step(-1)"><ChevronLeft :size="28" /></button>
        <img v-if="kind === 'img'" :key="cur.path" :src="downloadUrl(cur.path, true)" class="pimg" :style="{ transform: `scale(${zoom}) rotate(${rot}deg)` }" @dblclick="zoom = zoom === 1 ? 2 : 1" />
        <video v-else-if="kind === 'vid'" :key="cur.path" :src="downloadUrl(cur.path, true)" controls autoplay class="pvid"></video>
        <div v-else-if="kind === 'aud'" class="paud card"><Music :size="64" /><b>{{ cur.name }}</b><audio :key="cur.path" :src="downloadUrl(cur.path, true)" controls autoplay></audio></div>
        <iframe v-else-if="kind === 'pdf'" :key="cur.path" :src="downloadUrl(cur.path, true)" class="pdf"></iframe>
        <div v-else-if="kind === 'text'" class="ptext card">
          <div v-if="text === null" class="row"><span class="spinner"></span></div>
          <div v-else-if="textErr" class="notice warn small">{{ textErr }}</div>
          <table v-else-if="isCsv" class="table small"><tbody><tr v-for="(r, i) in csvRows" :key="i"><td v-for="(c, j) in r" :key="j">{{ c }}</td></tr></tbody></table>
          <pre v-else class="code"><code><span v-for="(l, i) in lines" :key="i" class="ln"><i>{{ i + 1 }}</i><span :class="lineClass(l)">{{ l }}</span>
</span></code></pre>
        </div>
        <div v-else class="card col" style="align-items: center; padding: 40px"><FileQuestion :size="56" /><span>{{ t('Pas d’aperçu pour ce type de fichier.') }}</span></div>
        <button v-if="items.length > 1" class="nav-btn right" @click="step(1)"><ChevronRight :size="28" /></button>
      </div>
    </div>
  </Teleport>
</template>

<script setup>
import { computed, nextTick, onMounted, ref, watch } from 'vue'
import { X, Download, ChevronLeft, ChevronRight, ZoomIn, RotateCw, PencilLine, Music, FileQuestion, FileImage, FileVideo, FileText, FileAudio } from 'lucide-vue-next'
import { api, bytes, downloadUrl } from '../api'
import { t } from '../i18n'

const props = defineProps({ items: Array, start: Number, canEdit: Boolean })
const emit = defineEmits(['close', 'edit'])
const root = ref(null)
const idx = ref(props.start || 0)
const zoom = ref(1)
const rot = ref(0)
const text = ref(null)
const textErr = ref('')
const cur = computed(() => props.items[idx.value])
const kind = computed(() => kindOf(cur.value.ext))
const icon = computed(() => ({ img: FileImage, vid: FileVideo, aud: FileAudio })[kind.value] || FileText)
const lines = computed(() => (text.value || '').split('\n').slice(0, 20000))
const isCsv = computed(() => ['csv', 'tsv'].includes(cur.value.ext))
const csvRows = computed(() => {
  const sep = cur.value.ext === 'tsv' ? '\t' : (text.value || '').split('\n')[0].includes(';') ? ';' : ','
  return (text.value || '').split('\n').slice(0, 2000).filter(Boolean).map((l) => l.split(sep))
})
function lineClass(l) {
  const s = l.trim()
  if (/^[#;]/.test(s) || s.startsWith('//')) return 'c-com'
  if (/^\[.*\]$/.test(s)) return 'c-sec'
  if (/^[\w.\-]+\s*[=:]/.test(s)) return 'c-key'
  return ''
}
async function loadText() {
  text.value = null; textErr.value = ''
  if (kind.value !== 'text') return
  try { text.value = (await api.get(`/files/read?path=${encodeURIComponent(cur.value.path)}`)).content } catch (e) { textErr.value = e.message; text.value = '' }
}
function step(d) { idx.value = (idx.value + d + props.items.length) % props.items.length; zoom.value = 1; rot.value = 0 }
function onKey(e) {
  if (e.key === 'ArrowRight') step(1)
  else if (e.key === 'ArrowLeft') step(-1)
  else if (e.key === 'Escape') emit('close')
}
watch(cur, loadText)
onMounted(() => { loadText(); nextTick(() => root.value?.focus()) })
</script>

<script>
const K = {
  img: ['jpg', 'jpeg', 'png', 'gif', 'webp', 'avif', 'bmp', 'ico'],
  vid: ['mp4', 'm4v', 'webm', 'mkv', 'mov', 'ogv'],
  aud: ['mp3', 'm4a', 'aac', 'flac', 'wav', 'ogg', 'oga', 'opus'],
  pdf: ['pdf'],
  text: ['txt', 'md', 'log', 'ini', 'conf', 'cfg', 'csv', 'tsv', 'json', 'yml', 'yaml', 'toml', 'xml', 'html', 'htm', 'svg', 'sh', 'py', 'js', 'ts', 'rs', 'c', 'h', 'cpp', 'css', 'nfo', 'srt', 'env', 'properties'],
}
export function kindOf(ext) {
  for (const [k, l] of Object.entries(K)) if (l.includes(ext)) return k
  return null
}
</script>

<style scoped>
.pv { position: fixed; inset: 0; z-index: 95000; background: rgba(4, 6, 14, 0.92); display: flex; flex-direction: column; outline: none; }
.pvbar { display: flex; align-items: center; gap: 10px; padding: 10px 16px; background: rgba(255, 255, 255, 0.04); border-bottom: 1px solid var(--border); }
.pvbody { flex: 1; min-height: 0; display: grid; place-items: center; position: relative; padding: 16px 70px; overflow: auto; }
.pimg { max-width: 100%; max-height: 100%; object-fit: contain; transition: transform 0.2s; border-radius: 6px; }
.pvid { max-width: 100%; max-height: 100%; border-radius: 8px; background: #000; }
.paud { display: flex; flex-direction: column; align-items: center; gap: 16px; padding: 40px 60px; }
.pdf { width: min(1100px, 100%); height: 100%; border: 0; border-radius: 8px; background: #fff; }
.ptext { width: min(1100px, 100%); height: 100%; overflow: auto; padding: 0; background: #0d1120; }
.code { margin: 0; padding: 12px 0; font: 12.5px/1.55 var(--mono, ui-monospace, monospace); white-space: pre; }
.ln { display: block; padding-right: 16px; }
.ln i { display: inline-block; width: 52px; padding-right: 12px; text-align: right; color: var(--faint, #667); font-style: normal; user-select: none; }
.c-com { color: #7f8aa3; font-style: italic; }
.c-sec { color: #ffb347; font-weight: 600; }
.c-key { color: #8fd3ff; }
.nav-btn { position: absolute; top: 50%; transform: translateY(-50%); width: 48px; height: 48px; border-radius: 50%; border: 1px solid var(--border); background: rgba(255, 255, 255, 0.06); color: #fff; display: grid; place-items: center; cursor: pointer; }
.nav-btn:hover { background: rgba(255, 255, 255, 0.14); }
.left { left: 12px; } .right { right: 12px; }
</style>

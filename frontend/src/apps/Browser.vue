<template>
  <div v-if="cur" class="br">
    <!-- onglets -->
    <div class="tabsbar">
      <div v-for="tb in tabs" :key="tb.id" class="btab" :class="{ on: tb.id === cur.id }" @click="curId = tb.id" @auxclick.middle="close(tb)">
        <component :is="tb.kind === 'home' ? House : tb.kind === 'app' ? Boxes : Globe" :size="13" />
        <span class="ellipsis">{{ tb.title }}</span>
        <button class="x" @click.stop="close(tb)"><X :size="12" /></button>
      </div>
      <button class="btn ghost sm icon" :title="t('Nouvel onglet')" @click="newTab()"><Plus :size="15" /></button>
    </div>
    <!-- barre d'adresse -->
    <div class="nav">
      <button class="btn sm icon" :disabled="cur.idx <= 0" @click="go(-1)"><ArrowLeft :size="15" /></button>
      <button class="btn sm icon" :disabled="cur.idx >= cur.history.length - 1" @click="go(1)"><ArrowRight :size="15" /></button>
      <button class="btn sm icon" @click="reload"><RotateCw :size="14" /></button>
      <button class="btn sm icon" @click="navigate('nas:home')"><House :size="14" /></button>
      <form class="addr" @submit.prevent="navigate(addr)">
        <component :is="cur.kind === 'app' ? ShieldCheck : cur.kind === 'web' ? Globe : Search" :size="14" class="muted" />
        <input v-model="addr" :placeholder="t('Rechercher ou saisir une adresse, ou le nom d’une app du NAS')" @focus="(e) => e.target.select()" />
      </form>
      <button class="btn sm icon" :class="{ primary: isFav }" :title="t('Favori')" :disabled="cur.kind === 'home'" @click="toggleFav"><Star :size="14" /></button>
      <button class="btn sm icon" :title="t('Ouvrir dans un nouvel onglet')" :disabled="cur.kind === 'home'" @click="external"><ExternalLink :size="14" /></button>
    </div>

    <div v-if="cur.kind === 'web' && !hideHint" class="hint">
      <Info :size="14" />
      <span>{{ t('Si la page reste blanche, ce site refuse d’être affiché dans une autre page.') }}</span>
      <button v-if="firefox" class="btn sm primary" @click="openInFirefox(cur.url)">{{ t('Ouvrir avec Firefox du NAS') }}</button>
      <button class="btn sm" @click="external">{{ t('Nouvel onglet') }}</button>
      <button class="btn sm ghost icon" @click="hideHint = true"><X :size="12" /></button>
    </div>

    <div class="view">
      <template v-for="tb in tabs" :key="tb.id">
        <iframe v-if="tb.kind !== 'home'" v-show="tb.id === cur.id" :key="tb.id + ':' + tb.reload" :src="tb.src"
          allow="fullscreen; clipboard-read; clipboard-write; autoplay; camera; microphone" referrerpolicy="no-referrer-when-downgrade"></iframe>
      </template>
      <!-- page d'accueil -->
      <div v-if="cur.kind === 'home'" class="home">
        <div class="hero">
          <img src="/favicon.svg" width="54" height="54" alt="" />
          <form class="bigsearch glass" @submit.prevent="navigate(q)"><Search :size="18" /><input v-model="q" :placeholder="t('Rechercher sur le web ou ouvrir une app')" autofocus /></form>
        </div>

        <div class="sec">
          <h4>{{ t('Applications du NAS') }}</h4>
          <div class="grid">
            <button v-for="a in apps" :key="a.id" class="tile" @click="openApp(a.id, a.title, a.index_path)">
              <div class="app-icon md" style="background:#ffffff14"><span class="ini">{{ a.title[0] }}</span><img v-if="a.icon" :src="a.icon" alt="" @error="(e) => (e.target.style.visibility = 'hidden')" /></div>
              <span class="ellipsis small">{{ a.title }}</span>
            </button>
            <button v-for="c in extraContainers" :key="c.Names" class="tile" @click="openApp(c.Names, c.Names, '/')">
              <div class="app-icon md" style="background: linear-gradient(135deg,#2496ed,#3ec6ff)"><Container :size="20" /></div>
              <span class="ellipsis small">{{ c.Names }}</span>
            </button>
          </div>
          <div v-if="!apps.length && !extraContainers.length" class="muted small">{{ t('Aucune application avec interface web pour l’instant.') }}</div>
        </div>

        <div class="sec" v-if="favs.length">
          <h4>{{ t('Favoris') }}</h4>
          <div class="favs">
            <div v-for="f in favs" :key="f.url" class="fav card hover" @click="navigate(f.url)">
              <component :is="f.url.startsWith('app:') ? Boxes : Globe" :size="16" />
              <span class="ellipsis">{{ f.title }}</span>
              <button class="x" @click.stop="removeFav(f)"><X :size="12" /></button>
            </div>
          </div>
        </div>

        <div class="sec">
          <div class="card ff">
            <div class="app-icon md" style="background: linear-gradient(135deg,#ff9500,#ff3b30)"><Flame :size="22" /></div>
            <div class="col" style="gap: 3px; flex: 1">
              <b>{{ t('Navigateur complet : Firefox qui tourne sur le NAS') }}</b>
              <span class="small muted">{{ t('Pour les sites qui refusent l’affichage intégré (Google, banques…) et pour naviguer depuis le réseau du NAS. Affiché ici, protégé par votre session.') }}</span>
            </div>
            <button v-if="firefox" class="btn primary" @click="openApp('firefox', 'Firefox', '/')">{{ t('Ouvrir Firefox') }}</button>
            <button v-else-if="isAdmin" class="btn primary" :disabled="installing" @click="installFirefox"><span v-if="installing" class="spinner"></span>{{ t('Installer Firefox') }}</button>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup>
import { computed, onMounted, reactive, ref, watch } from 'vue'
import {
  House, Boxes, Globe, X, Plus, ArrowLeft, ArrowRight, RotateCw, ShieldCheck, Search, Star, ExternalLink, Info,
  Container, Flame,
} from 'lucide-vue-next'
import { api, appUrl } from '../api'
import { store, toast, toastError, pollJobsSoon, waitJob } from '../store'
import { t } from '../i18n'

const FAV_KEY = 'nb_browser_favs'
let nextId = 1
const tabs = ref([])
const curId = ref(0)
const addr = ref('')
const q = ref('')
const apps = ref([])
const containers = ref([])
const favs = ref([])
const hideHint = ref(false)
const installing = ref(false)
const isAdmin = computed(() => store.user.role === 'admin')
const cur = computed(() => tabs.value.find((x) => x.id === curId.value) || tabs.value[0])
const firefox = computed(() => apps.value.some((a) => a.id === 'firefox'))
const extraContainers = computed(() => containers.value.filter((c) => c.State === 'running' && /->\d+\/tcp/.test(c.Ports || '') && !apps.value.some((a) => c.Names === a.id || (c.Labels || '').includes(`com.docker.compose.project=${a.id}`))))
const isFav = computed(() => cur.value && favs.value.some((f) => f.url === cur.value.url))

function newTab(url = 'nas:home') {
  const tb = reactive({ id: nextId++, kind: 'home', title: t('Accueil'), url: 'nas:home', src: '', history: [], idx: -1, reload: 0 })
  tabs.value.push(tb)
  curId.value = tb.id
  navigate(url)
}
function close(tb) {
  const i = tabs.value.indexOf(tb)
  tabs.value.splice(i, 1)
  if (!tabs.value.length) newTab()
  else if (curId.value === tb.id) curId.value = tabs.value[Math.max(0, i - 1)].id
}

/** Transforme ce que l'utilisateur a tapé en destination */
function resolve(input) {
  const s = (input || '').trim()
  if (!s || s === 'nas:home') return { kind: 'home', url: 'nas:home', title: t('Accueil') }
  if (s.startsWith('app:')) {
    const [id, ...rest] = s.slice(4).split('/')
    const a = apps.value.find((x) => x.id === id)
    return { kind: 'app', url: s, src: appUrl(id, '/' + rest.join('/')), title: a?.title || id }
  }
  const app = apps.value.find((a) => a.id.toLowerCase() === s.toLowerCase() || a.title.toLowerCase() === s.toLowerCase())
  if (app) return { kind: 'app', url: 'app:' + app.id, src: appUrl(app.id, app.index_path || '/'), title: app.title }
  let url = s
  if (!/^https?:\/\//i.test(url)) {
    if (/^[\w-]+(\.[\w-]+)+(:\d+)?(\/.*)?$/.test(url) || /^(localhost|\d+\.\d+\.\d+\.\d+)(:\d+)?/.test(url)) url = 'https://' + url
    else url = 'https://duckduckgo.com/?q=' + encodeURIComponent(s)
  }
  let host = url
  try { host = new URL(url).hostname } catch { /* */ }
  return { kind: 'web', url, src: url, title: host }
}
function navigate(input, push = true) {
  const tb = cur.value
  const d = resolve(input)
  Object.assign(tb, { kind: d.kind, url: d.url, src: d.src || '', title: d.title })
  tb.reload++
  if (push) {
    tb.history.splice(tb.idx + 1)
    tb.history.push(d.url)
    tb.idx = tb.history.length - 1
  }
  addr.value = d.kind === 'home' ? '' : d.url
  hideHint.value = false
  q.value = ''
}
function go(delta) {
  const tb = cur.value
  tb.idx = Math.min(Math.max(0, tb.idx + delta), tb.history.length - 1)
  navigate(tb.history[tb.idx], false)
}
function reload() { if (cur.value.kind !== 'home') cur.value.reload++ }
function external() {
  const u = cur.value.kind === 'app' ? cur.value.src : cur.value.url
  window.open(u, '_blank', 'noopener')
}
function openApp(id, title, path) { navigate(`app:${id}${path && path !== '/' ? path : ''}`); cur.value.title = title }
function openInFirefox(url) {
  navigator.clipboard?.writeText(url).catch(() => {})
  toast(t('Adresse copiée : collez-la dans Firefox (Ctrl+V)'), 'info', 6000)
  newTab('app:firefox')
}
function saveFavs() { try { localStorage.setItem(FAV_KEY, JSON.stringify(favs.value)) } catch { /* */ } }
function toggleFav() {
  const u = cur.value.url
  const i = favs.value.findIndex((f) => f.url === u)
  i >= 0 ? favs.value.splice(i, 1) : favs.value.push({ url: u, title: cur.value.title })
  saveFavs()
}
function removeFav(f) { favs.value = favs.value.filter((x) => x !== f); saveFavs() }
async function installFirefox() {
  installing.value = true
  try {
    const r = await api.post('/store/install', { id: 'firefox' })
    toast(t('Installation de Firefox (quelques minutes)…'), 'info')
    pollJobsSoon()
    await waitJob(r.job)
    await load()
    openApp('firefox', 'Firefox', '/')
  } catch (e) { toastError(e) } finally { installing.value = false }
}
async function load() {
  try { apps.value = await api.get('/apps') } catch { /* Docker indisponible */ }
  try { containers.value = await api.get('/docker/containers') } catch { /* */ }
}
watch(curId, () => { addr.value = cur.value?.kind === 'home' ? '' : cur.value?.url || '' })

onMounted(async () => {
  try { favs.value = JSON.parse(localStorage.getItem(FAV_KEY) || '[]') } catch { favs.value = [] }
  await load()
  newTab()
})
</script>

<style scoped>
.br { display: flex; flex-direction: column; height: 100%; }
.tabsbar { display: flex; align-items: center; gap: 4px; padding: 6px 8px 0; overflow-x: auto; }
.btab { display: flex; align-items: center; gap: 7px; height: 32px; padding: 0 8px 0 12px; min-width: 120px; max-width: 220px; border-radius: 10px 10px 0 0; background: var(--panel); color: var(--muted); cursor: pointer; font-size: 12.5px; border: 1px solid var(--border); border-bottom: none; }
.btab.on { background: var(--panel-2); color: var(--text); }
.btab .ellipsis { flex: 1; }
.x { width: 20px; height: 20px; border: none; background: none; color: inherit; border-radius: 6px; display: grid; place-items: center; cursor: pointer; flex: none; }
.x:hover { background: var(--panel-2); }
.nav { display: flex; align-items: center; gap: 6px; padding: 7px 10px; border-top: 1px solid var(--border); border-bottom: 1px solid var(--border); background: var(--panel-2); }
.addr { flex: 1; display: flex; align-items: center; gap: 8px; height: 32px; padding: 0 12px; border-radius: 10px; background: var(--panel); border: 1px solid var(--border); }
.addr input { flex: 1; background: none; border: none; outline: none; color: var(--text); font: inherit; }
.hint { display: flex; align-items: center; gap: 8px; padding: 6px 12px; font-size: 12.5px; color: var(--muted); background: color-mix(in srgb, var(--info) 10%, transparent); border-bottom: 1px solid var(--border); flex-wrap: wrap; }
.hint span { flex: 1; }
.view { flex: 1; position: relative; min-height: 0; }
iframe { position: absolute; inset: 0; width: 100%; height: 100%; border: 0; background: #fff; }
.home { position: absolute; inset: 0; overflow: auto; padding: 34px 28px; display: flex; flex-direction: column; gap: 26px; }
.hero { display: flex; flex-direction: column; align-items: center; gap: 18px; }
.bigsearch { width: min(640px, 100%); display: flex; align-items: center; gap: 10px; height: 48px; padding: 0 18px; border-radius: 16px; box-shadow: none; }
.bigsearch input { flex: 1; background: none; border: none; outline: none; color: var(--text); font: inherit; font-size: 15px; }
.sec { display: flex; flex-direction: column; gap: 12px; max-width: 980px; width: 100%; margin: 0 auto; }
.grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(96px, 1fr)); gap: 8px; }
.tile { display: flex; flex-direction: column; align-items: center; gap: 8px; padding: 12px 6px; border-radius: 14px; background: none; border: 1px solid transparent; color: var(--text); cursor: pointer; font: inherit; min-width: 0; }
.tile:hover { background: var(--panel); border-color: var(--border); }
.tile .ellipsis { max-width: 100%; }
.favs { display: grid; grid-template-columns: repeat(auto-fill, minmax(200px, 1fr)); gap: 8px; }
.fav { display: flex; align-items: center; gap: 8px; padding: 10px 12px; }
.fav .ellipsis { flex: 1; }
.ff { display: flex; align-items: center; gap: 14px; flex-wrap: wrap; }
</style>

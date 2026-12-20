<template>
  <div class="desktop" @click="menu = null; ctx = null">
    <!-- barre du haut -->
    <header class="topbar">
      <div class="row brand">
        <img src="/favicon.svg" width="26" height="26" alt="" />
        <strong>{{ store.hostname }}</strong>
      </div>
      <div class="search glass">
        <Search :size="16" />
        <input v-model="query" :placeholder="t('Rechercher une application…')" @keydown.enter="openFirst" />
      </div>
      <div class="row right-tools">
        <button v-if="isAdmin && store.update && store.update.available" class="btn ghost tb upd" :title="t('Mise à jour disponible')" @click="open(appById('settings'), { section: 'update' })">
          <ArrowUpCircle :size="18" /><span class="hide-sm">{{ store.update.latest }}</span>
        </button>
        <button class="btn ghost icon tb" :title="t('Tâches en cours')" @click.stop="menu = menu === 'jobs' ? null : 'jobs'">
          <Bell :size="18" />
          <span v-if="running" class="pill">{{ running }}</span>
        </button>
        <button class="btn ghost tb user" @click.stop="menu = menu === 'user' ? null : 'user'">
          <span class="avatar">{{ store.user.username[0].toUpperCase() }}</span>
          <span class="hide-sm">{{ store.user.username }}</span>
        </button>
      </div>

      <div v-if="menu === 'jobs'" class="dropdown glass jobs" @click.stop>
        <h4>{{ t('Tâches') }}</h4>
        <div v-if="!store.jobs.length" class="muted small pad">{{ t('Aucune tâche récente') }}</div>
        <div v-for="j in store.jobs.slice(0, 12)" :key="j.id" class="job">
          <div class="row between">
            <span class="ellipsis"><b>{{ j.title }}</b></span>
            <span class="badge" :class="j.status === 'done' ? 'ok' : j.status === 'error' ? 'danger' : 'info'">
              {{ j.status === 'running' ? (j.progress >= 0 ? Math.round(j.progress) + ' %' : t('en cours')) : j.status === 'done' ? t('terminé') : t('erreur') }}
            </span>
          </div>
          <div v-if="j.status === 'running'" class="progress" :class="{ indeterminate: j.progress < 0 }"><div :style="{ width: Math.max(2, j.progress) + '%' }"></div></div>
          <div v-if="j.message" class="tiny muted msg">{{ j.message }}</div>
        </div>
      </div>

      <div v-if="menu === 'user'" class="dropdown glass usermenu" @click.stop>
        <div class="muted small pad">{{ t('Connecté en tant que') }} <b>{{ store.user.username }}</b> · {{ roleLabel }}</div>
        <button class="item" @click="open(appById('settings'))"><Settings :size="16" />{{ t('Paramètres') }}</button>
        <button class="item" @click="toggleLang"><Languages :size="16" />{{ lang === 'fr' ? 'English' : 'Français' }}</button>
        <button class="item" @click="toggleTheme"><SunMoon :size="16" />{{ t('Thème clair / sombre') }}</button>
        <template v-if="store.user.role === 'admin'">
          <div class="sepl"></div>
          <button class="item" @click="power('reboot')"><RotateCcw :size="16" />{{ t('Redémarrer le NAS') }}</button>
          <button class="item danger-text" @click="power('shutdown')"><Power :size="16" />{{ t('Éteindre le NAS') }}</button>
        </template>
        <div class="sepl"></div>
        <button class="item" @click="logout"><LogOut :size="16" />{{ t('Se déconnecter') }}</button>
      </div>
    </header>

    <!-- contenu -->
    <main class="content">
      <aside class="widgets">
        <Widgets />
      </aside>
      <section class="apps-area">
        <div v-if="filteredInstalled.length || !query" class="group">
          <h4 class="gtitle">{{ t('Mes applications') }}</h4>
          <div class="grid">
            <button v-for="a in filteredInstalled" :key="a.id" class="tile" @click="openInstalled(a)" @contextmenu.prevent.stop="showCtx($event, a)">
              <div class="app-icon" :style="{ background: '#ffffff18' }">
                <span class="ini">{{ a.title[0] }}</span>
                <img v-if="a.icon" :src="a.icon" alt="" @error="(e) => (e.target.style.display = 'none')" />
                <span class="status" :class="a.status"></span>
              </div>
              <span v-if="isAdmin" class="more" role="button" :title="t('Options')" @click.stop="showCtx($event, a)"><MoreHorizontal :size="16" /></span>
              <span class="tname">{{ a.title }}</span>
            </button>
            <button v-if="!query && isAdmin" class="tile add" @click="open(appById('store'))">
              <div class="app-icon plus"><Plus :size="26" /></div>
              <span class="tname">{{ t('Ajouter') }}</span>
            </button>
          </div>
        </div>
        <div class="group">
          <h4 class="gtitle">{{ t('Système') }}</h4>
          <div class="grid">
            <button v-for="a in filteredSystem" :key="a.id" class="tile" @click="open(a)">
              <div class="app-icon" :style="{ background: a.color }"><component :is="a.icon" :size="28" /></div>
              <span class="tname">{{ t(a.name) }}</span>
            </button>
          </div>
        </div>
      </section>
    </main>

    <!-- fenêtres -->
    <Window v-for="w in store.windows" :key="w.id" :win="w" />

    <!-- barre des fenêtres ouvertes -->
    <nav v-if="store.windows.length" class="taskbar glass">
      <button v-for="w in store.windows" :key="w.id" class="task" :class="{ active: !w.minimized && w.z === store.zTop }" :title="w.title"
        @click="taskClick(w)">
        <div class="app-icon sm" :style="{ background: w.app.color }"><component :is="w.app.icon" :size="18" /></div>
      </button>
    </nav>

    <!-- menu contextuel des apps Docker -->
    <div v-if="ctx" class="dropdown glass ctx" :style="{ left: ctx.x + 'px', top: ctx.y + 'px' }" @click.stop>
      <div class="pad small"><b>{{ ctx.app.title }}</b></div>
      <button class="item" @click="openInstalled(ctx.app)"><AppWindow :size="15" />{{ t('Ouvrir') }}</button>
      <button class="item" @click="openTab(ctx.app)"><ExternalLink :size="15" />{{ t('Ouvrir dans un nouvel onglet') }}</button>
      <template v-if="isAdmin">
        <button v-if="ctx.app.status !== 'running'" class="item" @click="appAction(ctx.app, 'start')"><Play :size="15" />{{ t('Démarrer') }}</button>
        <button v-else class="item" @click="appAction(ctx.app, 'stop')"><Square :size="15" />{{ t('Arrêter') }}</button>
        <button class="item" @click="appAction(ctx.app, 'restart')"><RotateCcw :size="15" />{{ t('Redémarrer') }}</button>
        <button class="item" @click="appAction(ctx.app, 'update')"><Download :size="15" />{{ t('Mettre à jour') }}</button>
        <div class="sep"></div>
        <button class="item" @click="open(innerApps.appSettings, { key: 'app:' + ctx.app.id, app: ctx.app.id, title: t('Réglages — {n}', { n: ctx.app.title }) })"><SlidersHorizontal :size="15" />{{ t('Réglages (variables, dossiers, ports…)') }}</button>
        <button class="item" @click="open(appById('docker'), { app: ctx.app.id })"><Container :size="15" />{{ t('Gérer dans Docker') }}</button>
        <button class="item danger-text" @click="uninstall(ctx.app)"><Trash2 :size="15" />{{ t('Désinstaller') }}</button>
      </template>
    </div>
  </div>
</template>

<script setup>
import { computed, onMounted, onUnmounted, ref } from 'vue'
import {
  Search, Bell, Settings, Languages, SunMoon, RotateCcw, Power, LogOut, Package, Plus,
  ExternalLink, Play, Square, Download, SlidersHorizontal, Trash2, AppWindow, ArrowUpCircle,
  MoreHorizontal, Container,
} from 'lucide-vue-next'
import { store, openApp, focus, logout, toast, toastError, startJobsPolling, openContainerApp } from '../store'
import { api, appUrl } from '../api'
import { systemApps, appById, innerApps } from '../apps'
import { t, lang, setLang } from '../i18n'
import Window from '../components/Window.vue'
import Widgets from '../components/Widgets.vue'

const query = ref('')
const menu = ref(null)
const ctx = ref(null)
const installed = ref([])
const isAdmin = computed(() => store.user.role === 'admin')
const roleLabel = computed(() => ({ admin: t('Administrateur'), user: t('Utilisateur'), readonly: t('Lecture seule') })[store.user.role])
const running = computed(() => store.jobs.filter((j) => j.status === 'running').length)

const visibleSystem = computed(() => systemApps.filter((a) => !a.admin || isAdmin.value))
const q = computed(() => query.value.trim().toLowerCase())
const filteredSystem = computed(() => visibleSystem.value.filter((a) => !q.value || t(a.name).toLowerCase().includes(q.value)))
const filteredInstalled = computed(() => installed.value.filter((a) => !q.value || a.title.toLowerCase().includes(q.value)))

const open = (a, props) => { menu.value = null; ctx.value = null; openApp(a, props || {}) }
function openFirst() {
  if (filteredInstalled.value[0]) openInstalled(filteredInstalled.value[0])
  else if (filteredSystem.value[0]) open(filteredSystem.value[0])
}
function openInstalled(a) {
  ctx.value = null
  openContainerApp(a.id, a.title, a.icon, a.index_path || '/')
}
function openTab(a) {
  ctx.value = null
  window.open(appUrl(a.id, a.index_path || '/'), '_blank', 'noopener')
}
function showCtx(e, a) { ctx.value = { x: Math.min(e.clientX, innerWidth - 220), y: Math.min(e.clientY, innerHeight - 300), app: a } }
async function appAction(a, action) {
  ctx.value = null
  try { await api.post(`/apps/${a.id}/action`, { action }); toast(t('Action envoyée : {a}', { a: t(action) }), 'success'); loadInstalled() } catch (e) { toastError(e) }
}
async function uninstall(a) {
  ctx.value = null
  if (!confirm(t('Désinstaller {n} ? Les données dans /DATA/AppData/{id} sont conservées.', { n: a.title, id: a.id }))) return
  try { await api.post(`/apps/${a.id}/action`, { action: 'uninstall' }); toast(t('{n} désinstallée', { n: a.title }), 'success'); loadInstalled() } catch (e) { toastError(e) }
}
function taskClick(w) {
  if (w.minimized) { w.minimized = false; focus(w) }
  else if (w.z === store.zTop) w.minimized = true
  else focus(w)
}
function toggleLang() {
  const l = lang.value === 'fr' ? 'en' : 'fr'
  setLang(l)
  api.put('/auth/prefs', { lang: l }).catch(() => {})
}
function toggleTheme() {
  store.settings.theme = store.settings.theme === 'light' ? 'dark' : 'light'
  if (isAdmin.value) api.put('/system/settings', { theme: store.settings.theme }).catch(() => {})
}
async function power(action) {
  menu.value = null
  const msg = action === 'reboot' ? t('Redémarrer le NAS maintenant ?') : t('Éteindre le NAS maintenant ?')
  if (!confirm(msg)) return
  try { await api.post('/system/power', { action }); toast(action === 'reboot' ? t('Redémarrage…') : t('Extinction…')) } catch (e) { toastError(e) }
}

async function loadInstalled() {
  try { installed.value = await api.get('/apps') } catch { /* Docker pas encore prêt */ }
}
let timer
const onJob = (e) => { if (['app', 'store'].includes(e.detail.kind)) loadInstalled() }
onMounted(() => {
  loadInstalled()
  timer = setInterval(loadInstalled, 15000)
  startJobsPolling()
  if (isAdmin.value) api.get('/system/update/status').then((u) => (store.update = u)).catch(() => {})
  window.addEventListener('nb-job-done', onJob)
  window.addEventListener('nb-apps-changed', loadInstalled)
})
onUnmounted(() => {
  clearInterval(timer)
  window.removeEventListener('nb-job-done', onJob)
  window.removeEventListener('nb-apps-changed', loadInstalled)
})
</script>

<style scoped>
.desktop { height: 100%; display: flex; flex-direction: column; }
.topbar { height: 56px; flex: none; display: flex; align-items: center; gap: 16px; padding: 0 18px; position: relative; z-index: 5000; }
.brand { gap: 10px; font-size: 15px; min-width: 180px; text-shadow: 0 1px 10px rgba(0,0,0,.3); }
.search { flex: 0 1 420px; margin: 0 auto; display: flex; align-items: center; gap: 8px; height: 38px; padding: 0 14px; border-radius: 12px; box-shadow: none; }
.search input { flex: 1; background: none; border: none; outline: none; color: var(--text); font: inherit; }
.right-tools { min-width: 180px; justify-content: flex-end; }
.tb { position: relative; color: var(--text); }
.upd { color: var(--ok); gap: 6px; font-size: 12.5px; }
.pill { position: absolute; top: 2px; right: 2px; min-width: 16px; height: 16px; border-radius: 8px; background: var(--accent); color: #fff; font-size: 10px; display: grid; place-items: center; padding: 0 4px; }
.avatar { width: 26px; height: 26px; border-radius: 50%; background: linear-gradient(135deg, var(--accent), var(--accent-2)); color: #fff; display: grid; place-items: center; font-weight: 700; font-size: 12px; }
.dropdown { position: absolute; right: 16px; top: 54px; border-radius: 16px; padding: 8px; min-width: 240px; background: var(--glass-strong); display: flex; flex-direction: column; gap: 2px; }
.dropdown h4 { padding: 6px 8px; }
.dropdown .pad { padding: 6px 10px; }
.dropdown.jobs { width: 360px; max-height: 70vh; overflow: auto; right: 70px; }
.job { padding: 10px; border-radius: 10px; display: flex; flex-direction: column; gap: 6px; border: 1px solid var(--border); margin: 2px 4px; }
.job .msg { word-break: break-word; }
.item { display: flex; align-items: center; gap: 10px; padding: 9px 10px; border-radius: 9px; background: none; border: none; color: inherit; font: inherit; cursor: pointer; text-align: left; }
.item:hover { background: var(--panel-2); }
.sepl { height: 1px; background: var(--border); margin: 4px 6px; }
.ctx { position: fixed; right: auto; z-index: 99999; }

.content { flex: 1; min-height: 0; display: flex; gap: 22px; padding: 8px 22px 90px; overflow: auto; }
.widgets { width: 300px; flex: none; }
.apps-area { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 22px; padding-top: 6px; }
.gtitle { color: rgba(255,255,255,.75); text-shadow: 0 1px 8px rgba(0,0,0,.4); margin-bottom: 12px; padding-left: 4px; }
:root.light .gtitle { color: var(--muted); text-shadow: none; }
.grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(96px, 1fr)); gap: 10px; }
.tile { display: flex; flex-direction: column; align-items: center; gap: 9px; padding: 12px 6px; border-radius: 16px; background: none; border: 1px solid transparent; color: var(--text); cursor: pointer; font: inherit; transition: background .15s, transform .15s; }
.tile:hover { background: rgba(255,255,255,.08); border-color: rgba(255,255,255,.08); transform: translateY(-2px); }
.tile { position: relative; }
.tile .more { position: absolute; top: 4px; right: 4px; width: 26px; height: 26px; border-radius: 8px; display: grid; place-items: center; background: rgba(0,0,0,.45); color: #fff; opacity: 0; transition: opacity .15s; }
.tile:hover .more { opacity: 1; }
.tile .more:hover { background: var(--accent); }
@media (hover: none) { .tile .more { opacity: .85; } }
.tile .app-icon { width: 60px; height: 60px; border-radius: 18px; position: relative; }
.tname { font-size: 12.5px; font-weight: 550; text-align: center; line-height: 1.25; text-shadow: 0 1px 8px rgba(0,0,0,.45); max-width: 100%; overflow: hidden; text-overflow: ellipsis; display: -webkit-box; -webkit-line-clamp: 2; -webkit-box-orient: vertical; }
:root.light .tname { text-shadow: none; }
.plus { background: rgba(255,255,255,.1); border: 1.5px dashed rgba(255,255,255,.35); box-shadow: none; }
.status { position: absolute; right: 4px; bottom: 4px; width: 11px; height: 11px; border-radius: 50%; border: 2px solid rgba(0,0,0,.4); background: var(--faint); }
.status.running { background: var(--ok); }
.status.partial { background: var(--warn); }
.status.stopped { background: var(--danger); }

.taskbar { position: fixed; bottom: 14px; left: 50%; transform: translateX(-50%); z-index: 4999; display: flex; gap: 6px; padding: 7px; border-radius: 18px; }
.task { background: none; border: none; padding: 3px; border-radius: 12px; cursor: pointer; position: relative; }
.task:hover { background: var(--panel-2); }
.task.active::after { content: ''; position: absolute; bottom: -3px; left: 50%; transform: translateX(-50%); width: 14px; height: 3px; border-radius: 3px; background: var(--accent); }

@media (max-width: 960px) {
  .widgets { display: none; }
  .hide-sm { display: none; }
  .brand { min-width: 0; }
  .brand strong { display: none; }
  .right-tools { min-width: 0; }
}
</style>

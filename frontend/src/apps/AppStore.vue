<template>
  <div class="store">
    <header class="shead">
      <div class="row wrap" style="gap: 12px">
        <div class="col" style="gap: 2px">
          <h2>{{ t('Boutique d’applications') }}</h2>
          <span class="tiny muted">{{ t('{n} applications prêtes à installer en un clic', { n: apps.length }) }}</span>
        </div>
        <div class="grow"></div>
        <div class="search">
          <Search :size="16" /><input v-model="q" :placeholder="t('Rechercher une application…')" />
          <button v-if="q" class="x" @click="q = ''"><X :size="14" /></button>
        </div>
        <button class="btn sm ghost" :class="{ primary: view === 'sources' }" @click="view = view === 'sources' ? 'apps' : 'sources'; loadSources()"><Library :size="15" />{{ t('Sources') }}</button>
        <button class="btn sm icon ghost" @click="refresh" :title="t('Mettre à jour les catalogues')"><RefreshCw :size="15" /></button>
      </div>
      <div v-if="view === 'apps'" class="chips">
        <button class="chip" :class="{ on: !cat }" @click="cat = ''"><LayoutGrid :size="14" />{{ t('Toutes') }}</button>
        <button v-for="c in categories" :key="c" class="chip" :class="{ on: cat === c }" @click="cat = c"><component :is="catIcon(c)" :size="14" />{{ c }}</button>
      </div>
    </header>

    <div class="sbody">
      <template v-if="view === 'apps'">
        <div v-if="loading" class="empty"><div class="spinner"></div></div>
        <div v-else-if="!apps.length" class="empty"><Store :size="44" />{{ t('Catalogue vide : cliquez sur ⟳ pour télécharger les catalogues (connexion Internet requise).') }}</div>

        <section v-if="!q && !cat && featured.length" class="featured">
          <div class="hero" :style="{ '--h': hue(featured[0].id) }" @click="openApp(featured[0])">
            <img class="hero-bg" :src="featured[0].icon" alt="" @error="hideImg" />
            <div class="hero-in">
              <span class="kicker"><Sparkles :size="13" />{{ t('À la une') }}</span>
              <div class="row" style="gap: 16px">
                <div class="sicon xl"><span class="ini">{{ featured[0].title[0] }}</span><img :src="featured[0].icon" alt="" @error="hideImg" /></div>
                <div class="col" style="gap: 4px; min-width: 0">
                  <h3>{{ featured[0].title }}</h3>
                  <span class="muted clamp2">{{ featured[0].tagline }}</span>
                </div>
              </div>
              <div class="row">
                <button v-if="!featured[0].installed && isAdmin" class="pill solid" :disabled="installing[featured[0].id]" @click.stop="install(featured[0])"><span v-if="installing[featured[0].id]" class="spinner"></span>{{ t('Installer') }}</button>
                <span v-else-if="featured[0].installed" class="pill done"><Check :size="13" />{{ t('Installée') }}</span>
                <span class="tiny muted">{{ featured[0].category }}</span>
              </div>
            </div>
          </div>
          <div class="side">
            <div v-for="a in featured.slice(1)" :key="a.id" class="mini" :style="{ '--h': hue(a.id) }" @click="openApp(a)">
              <div class="sicon"><span class="ini">{{ a.title[0] }}</span><img :src="a.icon" alt="" @error="hideImg" /></div>
              <div class="col" style="gap: 2px; min-width: 0; flex: 1">
                <b class="ellipsis">{{ a.title }}</b>
                <span class="tiny muted clamp1">{{ a.tagline }}</span>
              </div>
              <ChevronRight :size="16" class="faint" />
            </div>
          </div>
        </section>

        <div v-if="apps.length" class="row between sec">
          <h4>{{ q ? t('Résultats') : cat || t('Toutes les applications') }}</h4>
          <span class="tiny faint">{{ shown.length }}</span>
        </div>
        <div v-if="apps.length && !shown.length" class="empty small"><SearchX :size="36" />{{ t('Aucune application ne correspond.') }}</div>
        <div class="grid">
          <div v-for="a in shown" :key="a.id" class="appcard" @click="openApp(a)">
            <div class="sicon"><span class="ini">{{ a.title[0] }}</span><img v-if="a.icon" :src="a.icon" alt="" loading="lazy" @error="hideImg" /></div>
            <div class="col body">
              <b class="ellipsis">{{ a.title }}</b>
              <span class="tiny faint ellipsis">{{ a.category }}<template v-if="a.source && a.source !== 'nasbyoni'"> · {{ a.source }}</template></span>
              <span class="small muted clamp2">{{ a.tagline || a.description }}</span>
            </div>
            <div class="act">
              <span v-if="a.installed" class="pill done"><Check :size="13" /></span>
              <button v-else-if="isAdmin" class="pill" :disabled="installing[a.id]" @click.stop="install(a)">
                <span v-if="installing[a.id]" class="spinner"></span><template v-else>{{ t('Installer') }}</template></button>
            </div>
          </div>
        </div>
      </template>

      <template v-else>
        <div class="notice info small"><Info :size="16" />{{ t('nasbyoni accepte plusieurs catalogues au format CasaOS / ZimaOS (archive .zip d’un dépôt contenant un dossier Apps/) et votre propre catalogue (dossier local ou .zip).') }}</div>
        <div class="table-wrap"><table class="table">
          <thead><tr><th>{{ t('Nom') }}</th><th>{{ t('Adresse') }}</th><th>{{ t('Apps') }}</th><th></th></tr></thead>
          <tbody><tr v-for="s in sources" :key="s.id"><td><b>{{ s.name }}</b></td><td class="mono tiny">{{ s.url }}</td><td>{{ s.apps }}</td>
            <td class="actions"><button v-if="s.url !== 'builtin'" class="btn sm danger icon" @click="delSource(s)"><Trash2 :size="14" /></button></td></tr></tbody>
        </table></div>
        <div class="card form cols-2">
          <div class="field"><label>{{ t('Nom') }}</label><input class="input" v-model.trim="ns.name" placeholder="BigBear CasaOS" /></div>
          <div class="field"><label>{{ t('URL du .zip ou dossier local') }}</label><input class="input mono" v-model.trim="ns.url" placeholder="https://github.com/bigbeartechworld/big-bear-casaos/archive/refs/heads/master.zip" /></div>
          <div class="span-2 row"><div class="grow"></div><button class="btn primary" :disabled="!ns.name || !ns.url" @click="addSource"><Plus :size="14" />{{ t('Ajouter la source') }}</button></div>
        </div>
      </template>
    </div>

    <Modal v-if="cur" :title="cur.app.title" width="min(820px,96vw)" @close="cur = null">
      <div class="row">
        <div class="sicon xl"><span class="ini">{{ cur.app.title[0] }}</span><img v-if="cur.app.icon" :src="cur.app.icon" alt="" @error="hideImg" /></div>
        <div class="col" style="gap: 4px">
          <b>{{ cur.app.tagline }}</b>
          <span class="tiny muted">{{ cur.app.category }} · {{ cur.app.developer }} · {{ t('port') }} {{ cur.app.port || '—' }} · {{ cur.app.source }}</span>
          <span v-if="cur.app.architectures.length" class="tiny faint">{{ cur.app.architectures.join(', ') }}</span>
        </div>
        <div class="grow"></div>
        <span v-if="cur.app.installed" class="badge ok">{{ t('Installée') }}</span>
        <button v-else-if="isAdmin" class="btn primary" :disabled="installing[cur.app.id]" @click="install(cur.app, advanced ? cur.compose : null)">{{ t('Installer') }}</button>
      </div>
      <div v-if="cur.app.screenshots.length" class="shots">
        <img v-for="s in cur.app.screenshots" :key="s" :src="s" alt="" loading="lazy" @error="hideImg" />
      </div>
      <p class="desc">{{ cur.app.description }}</p>
      <label class="check"><input type="checkbox" v-model="advanced" />{{ t('Paramètres avancés (modifier le docker-compose avant l’installation)') }}</label>
      <textarea v-if="advanced" class="input" rows="16" v-model="cur.compose" spellcheck="false"></textarea>
    </Modal>
  </div>
</template>

<script setup>
import { computed, onMounted, reactive, ref } from 'vue'
import {
  Search, Library, RefreshCw, Store, Check, Info, Trash2, Plus, X, LayoutGrid, Sparkles, ChevronRight, SearchX,
  Cloud, FolderOpen, Home, Film, Wrench, Network, Shield, Download, Code2, Gamepad2, Bot, MessageCircle, Camera, Database, Package,
} from 'lucide-vue-next'
import { api } from '../api'
import { store, toast, toastError, pollJobsSoon, waitJob } from '../store'
import { t } from '../i18n'
import Modal from '../components/Modal.vue'

const apps = ref([])
const categories = ref([])
const q = ref('')
const cat = ref('')
const view = ref('apps')
const loading = ref(true)
const sources = ref([])
const cur = ref(null)
const advanced = ref(false)
const installing = reactive({})
const ns = reactive({ name: '', url: '' })
const isAdmin = computed(() => store.user.role === 'admin')

const featuredIds = ['jellyfin', 'nextcloud', 'immich', 'homeassistant', 'home-assistant', 'tailscale', 'plex', 'vaultwarden', 'adguard-home', 'syncthing']
const featured = computed(() => featuredIds.map((id) => apps.value.find((a) => a.id === id)).filter(Boolean).slice(0, 4))
const shown = computed(() => {
  const s = q.value.trim().toLowerCase()
  return apps.value.filter((a) => (!cat.value || a.category === cat.value) && (!s || (a.title + a.tagline + a.description + a.category).toLowerCase().includes(s)))
})
const hideImg = (e) => (e.target.style.visibility = 'hidden')
const hue = (id) => [...id].reduce((h, c) => (h * 31 + c.charCodeAt(0)) % 360, 7)
const catIcons = [
  [/cloud/i, Cloud], [/fichier|file|stock/i, FolderOpen], [/maison|home|domot/i, Home], [/m[ée]dia|vid|music|photo/i, Film],
  [/outil|util|tool/i, Wrench], [/r[ée]seau|network/i, Network], [/s[ée]cu/i, Shield], [/t[ée]l[ée]charg|download/i, Download],
  [/d[ée]v/i, Code2], [/jeu|game/i, Gamepad2], [/\bia\b|ai|intell/i, Bot], [/chat|social|commun/i, MessageCircle],
  [/photo|image/i, Camera], [/base|data/i, Database],
]
const catIcon = (c) => (catIcons.find(([r]) => r.test(c)) || [null, Package])[1]

async function load() {
  try { const r = await api.get('/store/apps'); apps.value = r.apps; categories.value = r.categories } catch (e) { toastError(e) } finally { loading.value = false }
}
async function loadSources() { try { sources.value = await api.get('/store/sources') } catch (e) { toastError(e) } }
async function refresh() {
  try {
    const r = await api.post('/store/refresh')
    toast(t('Mise à jour des catalogues…'))
    pollJobsSoon()
    await Promise.allSettled(r.jobs.map(waitJob))
    load(); loadSources()
  } catch (e) { toastError(e) }
}
async function openApp(a) {
  advanced.value = false
  try { const r = await api.get('/store/apps/' + a.id); cur.value = { app: a, compose: r.compose } } catch (e) { toastError(e) }
}
async function install(a, compose = null) {
  installing[a.id] = true
  try {
    const r = await api.post('/store/install', { id: a.id, compose })
    toast(t('Installation de {n} lancée', { n: a.title }), 'success')
    pollJobsSoon()
    cur.value = null
    await waitJob(r.job)
    a.installed = true
    window.dispatchEvent(new Event('nb-apps-changed'))
  } catch (e) { toastError(e) } finally { installing[a.id] = false }
}
async function addSource() {
  try { const r = await api.post('/store/sources', ns); ns.name = ''; ns.url = ''; if (r.job) { pollJobsSoon(); await waitJob(r.job) } loadSources(); load() } catch (e) { toastError(e) }
}
async function delSource(s) { if (confirm(t('Retirer la source {n} ?', { n: s.name }))) try { await api.del('/store/sources/' + s.id); loadSources(); load() } catch (e) { toastError(e) } }

onMounted(async () => {
  await load()
  // premier lancement : on télécharge les catalogues en ligne automatiquement
  if (isAdmin.value) {
    await loadSources()
    if (sources.value.some((s) => s.kind === 'zip' && !s.apps)) refresh()
  }
})
</script>

<style scoped>
.store { display: flex; flex-direction: column; height: 100%; }
.shead { padding: 18px 22px 12px; display: flex; flex-direction: column; gap: 14px; border-bottom: 1px solid var(--border); }
.shead h2 { margin: 0; font-size: 20px; letter-spacing: -0.01em; }
.search { display: flex; align-items: center; gap: 8px; height: 38px; padding: 0 14px; border-radius: 999px; background: var(--panel); border: 1px solid var(--border); width: min(360px, 100%); color: var(--faint); transition: border-color .15s, box-shadow .15s; }
.search:focus-within { border-color: var(--accent); box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent) 22%, transparent); }
.search input { flex: 1; background: none; border: none; outline: none; color: var(--text); font: inherit; }
.search .x { background: none; border: none; color: var(--faint); cursor: pointer; display: grid; place-items: center; }
.chips { display: flex; gap: 6px; overflow-x: auto; padding-bottom: 2px; scrollbar-width: none; }
.chip { display: inline-flex; align-items: center; gap: 6px; height: 32px; padding: 0 14px; border-radius: 999px; border: 1px solid transparent; background: var(--panel); color: var(--muted); cursor: pointer; font: inherit; font-size: 13px; white-space: nowrap; transition: background .15s, color .15s; }
.chip:hover { color: var(--text); background: var(--panel-2); }
.chip.on { background: var(--accent); color: #fff; font-weight: 600; }
.sbody { flex: 1; overflow: auto; padding: 20px 22px 28px; display: flex; flex-direction: column; gap: 18px; }
.sec h4 { margin: 0; font-size: 15px; }

/* icônes : carré clair façon iOS, lisible même pour les logos noirs */
.sicon { position: relative; width: 52px; height: 52px; flex: none; border-radius: 14px; background: #fff; display: grid; place-items: center; overflow: hidden; box-shadow: 0 2px 10px rgba(0,0,0,.25), inset 0 0 0 1px rgba(0,0,0,.06); }
.sicon img { position: absolute; background: #fff; inset: 7px; width: calc(100% - 14px); height: calc(100% - 14px); object-fit: contain; }
.sicon .ini { font-weight: 700; font-size: 20px; color: #555; }
.sicon.xl { width: 84px; height: 84px; border-radius: 22px; }
.sicon.xl img { background: #fff; inset: 10px; width: calc(100% - 20px); height: calc(100% - 20px); }

.featured { display: grid; grid-template-columns: minmax(0, 1.5fr) minmax(0, 1fr); gap: 14px; }
@media (max-width: 860px) { .featured { grid-template-columns: 1fr; } }
.hero { position: relative; overflow: hidden; border-radius: 20px; min-height: 210px; cursor: pointer; border: 1px solid var(--border);
  background: linear-gradient(135deg, hsl(var(--h) 70% 38% / .55), hsl(calc(var(--h) + 50) 70% 30% / .35)), var(--panel); }
.hero-bg { position: absolute; right: -40px; top: -40px; width: 300px; height: 300px; object-fit: contain; opacity: .18; filter: blur(2px) saturate(1.3); transform: rotate(-12deg); transition: transform .4s; }
.hero:hover .hero-bg { transform: rotate(-6deg) scale(1.05); }
.hero-in { position: relative; height: 100%; padding: 22px; display: flex; flex-direction: column; justify-content: space-between; gap: 16px; }
.hero h3 { margin: 0; font-size: 24px; letter-spacing: -0.01em; }
.kicker { display: inline-flex; align-items: center; gap: 6px; align-self: flex-start; font-size: 11.5px; font-weight: 700; letter-spacing: .06em; text-transform: uppercase; color: #fff; padding: 4px 10px; border-radius: 999px; background: rgba(255,255,255,.14); }
.side { display: flex; flex-direction: column; gap: 10px; }
.mini { flex: 1; display: flex; align-items: center; gap: 12px; padding: 12px 14px; border-radius: 16px; cursor: pointer; border: 1px solid var(--border);
  background: linear-gradient(90deg, hsl(var(--h) 60% 40% / .18), transparent 70%), var(--panel); transition: transform .15s, border-color .15s; }
.mini:hover { transform: translateX(2px); border-color: color-mix(in srgb, var(--accent) 50%, var(--border)); }
.mini .sicon { width: 44px; height: 44px; border-radius: 12px; }

.grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(300px, 1fr)); gap: 4px 18px; }
.appcard { display: flex; align-items: center; gap: 14px; padding: 12px 10px; border-radius: 14px; cursor: pointer; position: relative; transition: background .15s; }
.appcard::after { content: ''; position: absolute; left: 76px; right: 10px; bottom: 0; height: 1px; background: var(--border); }
.appcard:hover { background: var(--panel); }
.appcard:hover::after { opacity: 0; }
.appcard .body { gap: 1px; min-width: 0; flex: 1; }
.appcard .body b { font-size: 14.5px; }
.act { flex: none; }
.pill { display: inline-flex; align-items: center; justify-content: center; gap: 6px; min-width: 76px; height: 30px; padding: 0 14px; border-radius: 999px; border: none; cursor: pointer; font: inherit; font-size: 12.5px; font-weight: 700;
  background: color-mix(in srgb, var(--accent) 18%, transparent); color: var(--accent); transition: background .15s, transform .1s; }
.pill:hover { background: var(--accent); color: #fff; }
.pill:active { transform: scale(.96); }
.pill.solid { background: #fff; color: #111; }
.pill.solid:hover { background: #fff; filter: brightness(.92); color: #111; }
.pill.done { min-width: 0; width: 30px; padding: 0; background: color-mix(in srgb, var(--ok) 18%, transparent); color: var(--ok); cursor: default; }
.hero .pill.done { width: auto; padding: 0 12px; }
.pill .spinner { width: 13px; height: 13px; }
.clamp1 { display: -webkit-box; -webkit-line-clamp: 1; -webkit-box-orient: vertical; overflow: hidden; }
.clamp2 { display: -webkit-box; -webkit-line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; }
.shots { display: flex; gap: 10px; overflow-x: auto; }
.shots img { height: 200px; border-radius: 12px; border: 1px solid var(--border); }
.desc { white-space: pre-wrap; line-height: 1.6; color: var(--muted); margin: 0; }
</style>

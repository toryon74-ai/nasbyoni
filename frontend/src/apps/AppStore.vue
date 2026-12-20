<template>
  <div class="store">
    <header class="shead">
      <div class="row wrap">
        <h2>{{ t('Boutique d’applications') }}</h2>
        <div class="grow"></div>
        <div class="search">
          <Search :size="15" /><input v-model="q" :placeholder="t('Rechercher parmi {n} applications', { n: apps.length })" />
        </div>
        <button class="btn sm" :class="{ primary: view === 'sources' }" @click="view = view === 'sources' ? 'apps' : 'sources'; loadSources()"><Library :size="14" />{{ t('Sources') }}</button>
        <button class="btn sm" @click="refresh" :title="t('Mettre à jour les catalogues')"><RefreshCw :size="14" /></button>
      </div>
      <div v-if="view === 'apps'" class="chips">
        <button class="chip" :class="{ on: !cat }" @click="cat = ''">{{ t('Toutes') }}</button>
        <button v-for="c in categories" :key="c" class="chip" :class="{ on: cat === c }" @click="cat = c">{{ c }}</button>
      </div>
    </header>

    <div class="sbody">
      <template v-if="view === 'apps'">
        <div v-if="loading" class="empty"><div class="spinner"></div></div>
        <div v-else-if="!apps.length" class="empty"><Store :size="44" />{{ t('Catalogue vide : cliquez sur ⟳ pour télécharger les catalogues (connexion Internet requise).') }}</div>
        <div v-if="!q && !cat && featured.length" class="featured">
          <div v-for="a in featured" :key="a.id" class="feat card hover" @click="openApp(a)">
            <div class="app-icon" style="background:#ffffff14"><span class="ini">{{ a.title[0] }}</span><img :src="a.icon" alt="" @error="hideImg" /></div>
            <div class="col" style="gap: 4px; min-width: 0">
              <span class="tiny faint">{{ a.category }}</span>
              <b>{{ a.title }}</b>
              <span class="small muted clamp2">{{ a.tagline }}</span>
            </div>
          </div>
        </div>
        <div class="grid">
          <div v-for="a in shown" :key="a.id" class="card hover appcard" @click="openApp(a)">
            <div class="row">
              <div class="app-icon md" style="background:#ffffff14"><span class="ini">{{ a.title[0] }}</span><img v-if="a.icon" :src="a.icon" alt="" @error="hideImg" /></div>
              <div class="col" style="gap: 2px; min-width: 0; flex: 1">
                <b class="ellipsis">{{ a.title }}</b>
                <span class="tiny faint ellipsis">{{ a.category }} · {{ a.source }}</span>
              </div>
            </div>
            <span class="small muted clamp2">{{ a.tagline || a.description }}</span>
            <div class="row">
              <span v-if="a.installed" class="badge ok"><Check :size="12" />{{ t('Installée') }}</span>
              <div class="grow"></div>
              <button v-if="!a.installed && isAdmin" class="btn sm primary" :disabled="installing[a.id]" @click.stop="install(a)">
                <span v-if="installing[a.id]" class="spinner"></span>{{ t('Installer') }}</button>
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
        <div class="app-icon" style="background:#ffffff14"><img v-if="cur.app.icon" :src="cur.app.icon" alt="" /></div>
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
import { Search, Library, RefreshCw, Store, Package, Check, Info, Trash2, Plus } from 'lucide-vue-next'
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
  if (isAdmin.value && apps.value.length < 15) refresh()
})
</script>

<style scoped>
.store { display: flex; flex-direction: column; height: 100%; }
.shead { padding: 16px 20px 10px; display: flex; flex-direction: column; gap: 12px; border-bottom: 1px solid var(--border); }
.search { display: flex; align-items: center; gap: 8px; height: 34px; padding: 0 12px; border-radius: 10px; background: var(--panel); border: 1px solid var(--border); width: min(340px, 100%); }
.search input { flex: 1; background: none; border: none; outline: none; color: var(--text); font: inherit; }
.chips { display: flex; gap: 6px; overflow-x: auto; padding-bottom: 2px; }
.chip { height: 28px; padding: 0 12px; border-radius: 20px; border: 1px solid var(--border); background: var(--panel); color: var(--muted); cursor: pointer; font: inherit; font-size: 12.5px; white-space: nowrap; }
.chip.on { background: var(--accent); color: #fff; border-color: transparent; }
.sbody { flex: 1; overflow: auto; padding: 18px 20px; display: flex; flex-direction: column; gap: 16px; }
.featured { display: grid; grid-template-columns: repeat(auto-fill, minmax(240px, 1fr)); gap: 12px; }
.feat { display: flex; gap: 14px; align-items: center; padding: 18px; background: linear-gradient(135deg, color-mix(in srgb, var(--accent) 22%, transparent), color-mix(in srgb, var(--accent-2) 12%, transparent)); }
.grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(250px, 1fr)); gap: 12px; }
.appcard { display: flex; flex-direction: column; gap: 10px; padding: 14px; }
.clamp2 { display: -webkit-box; -webkit-line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; min-height: 2.6em; }
.shots { display: flex; gap: 10px; overflow-x: auto; }
.shots img { height: 200px; border-radius: 12px; border: 1px solid var(--border); }
.desc { white-space: pre-wrap; line-height: 1.6; color: var(--muted); margin: 0; }
</style>

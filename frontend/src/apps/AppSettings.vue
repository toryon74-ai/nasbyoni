<template>
  <div class="as">
    <header class="ash">
      <div class="app-icon md" style="background: #ffffff14"><img v-if="web.icon" :src="web.icon" alt="" @error="(e) => (e.target.style.display = 'none')" /><Box v-else :size="20" /></div>
      <div class="col" style="gap: 2px; flex: 1; min-width: 0">
        <b class="ellipsis">{{ heading }}</b>
        <span class="tiny muted">{{ kind === 'app' ? t('Application installée (docker-compose)') : kind === 'new' ? t('Nouveau conteneur') : t('Conteneur') }}</span>
      </div>
      <div v-if="kind === 'app'" class="seg">
        <button class="btn sm" :class="{ primary: view === 'form' }" @click="view = 'form'">{{ t('Réglages') }}</button>
        <button class="btn sm" :class="{ primary: view === 'yaml' }" @click="openYaml">docker-compose</button>
      </div>
    </header>

    <div v-if="loading" class="pad row"><span class="spinner"></span>{{ t('Chargement…') }}</div>
    <div v-else-if="err" class="pad"><div class="notice danger small">{{ err }}</div></div>

    <div v-else-if="view === 'form'" class="body">
      <div v-if="redirectApp" class="notice info small"><Info :size="16" />
        <span style="flex: 1">{{ t('Ce conteneur fait partie de l’application « {a} » : ses réglages se modifient dans l’application, pour qu’ils ne soient pas perdus à la prochaine mise à jour.', { a: redirectApp }) }}</span>
        <button class="btn sm primary" @click="switchToApp">{{ t('Ouvrir les réglages de l’app') }}</button></div>

      <section v-if="kind === 'app'" class="card col">
        <h4><AppWindow :size="15" />{{ t('Affichage dans le NAS') }}</h4>
        <div class="form cols-2">
          <div class="field"><label>{{ t('Nom affiché') }}</label><input class="input" v-model.trim="web.title" /></div>
          <div class="field"><label>{{ t('Icône (URL)') }}</label><input class="input" v-model.trim="web.icon" placeholder="https://…/icone.png" /></div>
          <div class="field"><label>{{ t('Port de l’interface web') }}</label><input class="input mono" v-model.trim="web.port" placeholder="8096" /></div>
          <div class="field"><label>{{ t('Protocole et chemin') }}</label>
            <div class="row"><select class="select" style="width: 100px" v-model="web.scheme"><option>http</option><option>https</option></select><input class="input mono" v-model.trim="web.index_path" placeholder="/" /></div></div>
        </div>
        <div v-if="services.length > 1" class="field"><label>{{ t('Service à modifier') }}</label>
          <select class="select" :value="service" @change="(e) => loadApp(e.target.value)"><option v-for="x in services" :key="x">{{ x }}</option></select>
          <span class="tiny faint">{{ t('Cette application contient plusieurs conteneurs.') }}</span></div>
      </section>

      <ContainerForm v-if="spec" :key="service + (spec.image || '')" :spec="spec" :networks="networks" :app-id="props.app" />

      <div v-if="variables.length" class="tiny faint">{{ t('Variables du fichier .env utilisables avec $NOM :') }} <span class="mono">{{ variables.map((v) => v.key).join(', ') }}</span></div>
    </div>

    <div v-else class="body">
      <textarea class="input yaml" v-model="yaml" spellcheck="false"></textarea>
    </div>

    <footer v-if="!loading && !err" class="asf">
      <label v-if="kind !== 'new'" class="check small"><input type="checkbox" v-model="pull" />{{ t('Télécharger la dernière version de l’image') }}</label>
      <div class="grow"></div>
      <span v-if="kind === 'container' && view === 'form'" class="tiny muted">{{ t('Le conteneur sera recréé (l’ancien est remis si ça échoue).') }}</span>
      <button class="btn" @click="close">{{ t('Annuler') }}</button>
      <button class="btn primary" :disabled="busy || (view === 'form' && (!spec || !spec.image)) || !!redirectApp" @click="save"><span v-if="busy" class="spinner"></span><Save v-else :size="15" />{{ kind === 'new' ? t('Créer et démarrer') : t('Enregistrer et redéployer') }}</button>
    </footer>
  </div>
</template>

<script setup>
import { computed, onMounted, ref } from 'vue'
import { Box, AppWindow, Info, Save } from 'lucide-vue-next'
import { api } from '../api'
import { toast, toastError, pollJobsSoon, closeWindow, openApp } from '../store'
import { innerApps } from '../apps'
import { t } from '../i18n'
import ContainerForm from '../components/ContainerForm.vue'

const props = defineProps({ app: String, container: String, image: String, preset: Object, win: Object })
const kind = computed(() => (props.app ? 'app' : props.container ? 'container' : 'new'))
const loading = ref(true)
const err = ref('')
const view = ref('form')
const spec = ref(null)
const services = ref([])
const service = ref('')
const variables = ref([])
const networks = ref([])
const web = ref({ title: '', icon: '', port: '', scheme: 'http', index_path: '/' })
const yaml = ref('')
const pull = ref(false)
const busy = ref(false)
const redirectApp = ref('')
const heading = computed(() => (kind.value === 'app' ? web.value.title || props.app : spec.value?.name || spec.value?.image || t('Nouveau conteneur')))

const empty = () => ({ image: props.image || '', name: '', env: [{ key: 'TZ', value: 'Europe/Paris' }], ports: [], volumes: [], devices: [], restart: 'unless-stopped', network: '', privileged: false, cap_add: [], memory_mb: 0, cpus: 0, command: '', hostname: '', labels: [], gpus: false, user: '' })

async function loadApp(svc = '') {
  const r = await api.get(`/apps/${props.app}/settings${svc ? '?service=' + encodeURIComponent(svc) : ''}`)
  spec.value = r.spec; services.value = r.services; service.value = r.service; variables.value = r.variables
  web.value = { ...web.value, ...r.webui, icon: r.webui.icon || '', port: r.webui.port || '' }
}
async function load() {
  loading.value = true
  try {
    networks.value = await api.get('/docker/networks').catch(() => [])
    if (kind.value === 'app') await loadApp()
    else if (kind.value === 'container') {
      const r = await api.get(`/docker/containers/${props.container}/spec`)
      spec.value = r.spec
      redirectApp.value = r.app || ''
    } else spec.value = props.preset ? JSON.parse(JSON.stringify(props.preset)) : empty()
  } catch (e) { err.value = e.message } finally { loading.value = false }
}
async function openYaml() {
  try { yaml.value = (await api.get(`/apps/${props.app}/compose`)).compose; view.value = 'yaml' } catch (e) { toastError(e) }
}
function switchToApp() { openApp(innerApps.appSettings, { key: 'app:' + redirectApp.value, app: redirectApp.value, title: redirectApp.value }); close() }
function close() { if (props.win) closeWindow(props.win) }

async function save() {
  busy.value = true
  try {
    if (kind.value === 'app' && view.value === 'yaml') {
      await api.put(`/apps/${props.app}/compose`, { compose: yaml.value })
      toast(t('Application redéployée'), 'success')
    } else if (kind.value === 'app') {
      await api.put(`/apps/${props.app}/settings`, { service: service.value, spec: spec.value, webui: web.value, pull: pull.value })
      toast(t('Redéploiement lancé : suivez-le dans les notifications'), 'success')
    } else if (kind.value === 'container') {
      await api.put(`/docker/containers/${props.container}/spec`, { spec: spec.value, pull: pull.value })
      toast(t('Le conteneur va être recréé'), 'success')
    } else {
      await api.post('/docker/containers/new', { spec: spec.value })
      toast(t('Création lancée'), 'success')
    }
    pollJobsSoon()
    window.dispatchEvent(new Event('nb-apps-changed'))
    close()
  } catch (e) { toastError(e) } finally { busy.value = false }
}
onMounted(load)
</script>

<style scoped>
.as { display: flex; flex-direction: column; height: 100%; }
.ash { display: flex; align-items: center; gap: 12px; padding: 14px 18px; border-bottom: 1px solid var(--border); }
.ash img { width: 100%; height: 100%; object-fit: contain; }
.seg { display: flex; gap: 4px; }
.body { flex: 1; min-height: 0; overflow: auto; padding: 16px 18px; display: flex; flex-direction: column; gap: 14px; }
.asf { display: flex; align-items: center; gap: 10px; padding: 12px 18px; border-top: 1px solid var(--border); background: var(--glass-strong); }
.yaml { flex: 1; min-height: 420px; font-family: var(--mono, ui-monospace, monospace); font-size: 12.5px; white-space: pre; }
.pad { padding: 18px; }
h4 { display: flex; align-items: center; gap: 6px; margin: 0; }
</style>

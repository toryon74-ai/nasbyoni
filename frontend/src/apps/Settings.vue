<template>
  <div class="app">
    <nav class="app-side">
      <button v-for="s in visible" :key="s.id" class="nav" :class="{ active: sec === s.id }" @click="go(s.id)"><component :is="s.icon" :size="17" />{{ t(s.label) }}</button>
    </nav>
    <section class="app-main">
      <!-- GÉNÉRAL -->
      <template v-if="sec === 'general'">
        <h2>{{ t('Général') }}</h2>
        <div class="card form cols-2">
          <div class="field"><label>{{ t('Nom du NAS') }}</label><div class="row"><input class="input" v-model.trim="hostname" /><button class="btn" @click="saveHostname">{{ t('Enregistrer') }}</button></div></div>
          <div class="field"><label>{{ t('Fuseau horaire') }}</label><div class="row">
            <input class="input" v-model="tz" list="tzs" /><datalist id="tzs"><option v-for="z in tzs" :key="z" :value="z" /></datalist>
            <button class="btn" @click="saveTz">{{ t('Enregistrer') }}</button></div></div>
        </div>
        <div class="card col" v-if="info">
          <h4>{{ t('Informations') }}</h4>
          <div class="kv"><span>{{ t('Système') }}</span><b>nasbyoni {{ info.version }} — {{ info.base }}</b></div>
          <div class="kv"><span>{{ t('Noyau') }}</span><b class="mono">{{ info.kernel }}</b></div>
          <div class="kv"><span>{{ t('Processeur') }}</span><b>{{ info.cpu_model }} ({{ info.cpu_threads }} threads)</b></div>
          <div class="kv"><span>{{ t('Mémoire') }}</span><b>{{ bytes(info.mem_total) }}</b></div>
          <div class="kv"><span>{{ t('Adresse IP') }}</span><b class="mono">{{ info.ips.join(', ') }}</b></div>
          <div class="kv"><span>{{ t('Partition système active') }}</span><b>{{ info.slot }}</b></div>
          <div class="kv"><span>{{ t('Virtualisation') }}</span><b>KVM {{ info.kvm ? '✓' : '✗' }} · IOMMU {{ info.iommu ? '✓' : '✗' }}</b></div>
        </div>
      </template>

      <!-- APPARENCE -->
      <template v-if="sec === 'look'">
        <h2>{{ t('Apparence') }}</h2>
        <div class="card col">
          <h4>{{ t('Fond d’écran') }}</h4>
          <div class="walls">
            <button v-for="w in walls" :key="w" class="wall" :class="['wp-' + w, { sel: store.settings.wallpaper === w }]" @click="setUi('wallpaper', w)"></button>
          </div>
          <div class="row"><input class="input" v-model.trim="customWall" :placeholder="t('ou URL d’une image (https://…)')" /><button class="btn" :disabled="!customWall" @click="setUi('wallpaper', customWall)">{{ t('Utiliser') }}</button></div>
          <label class="btn sm" style="align-self: flex-start"><ImagePlus :size="14" />{{ t('Envoyer une image depuis cet appareil') }}<input type="file" accept="image/jpeg,image/png,image/webp" hidden @change="uploadWall" /></label>
        </div>
        <div class="card col">
          <h4>{{ t('Thème') }}</h4>
          <div class="tabs"><button v-for="th in ['dark', 'light', 'auto']" :key="th" class="tab" :class="{ active: store.settings.theme === th }" @click="setUi('theme', th)">{{ { dark: t('Sombre'), light: t('Clair'), auto: t('Automatique') }[th] }}</button></div>
          <h4>{{ t('Couleur d’accent') }}</h4>
          <div class="row wrap">
            <button v-for="c in accents" :key="c" class="swatch" :style="{ background: c }" :class="{ sel: store.settings.accent === c }" @click="setUi('accent', c)"></button>
            <input type="color" :value="store.settings.accent" @change="(e) => setUi('accent', e.target.value)" />
          </div>
        </div>
        <div class="card col">
          <h4>{{ t('Bureau') }}</h4>
          <div class="tiny muted">{{ t('Ces réglages sont propres à votre compte.') }}</div>
          <div class="row wrap">
            <label v-for="w in widgetList" :key="w.k" class="check"><input type="checkbox" :checked="store.desk.widgets[w.k]" @change="saveDesk({ widgets: { ...store.desk.widgets, [w.k]: $event.target.checked } })" />{{ t(w.n) }}</label>
          </div>
          <div class="row wrap small">
            <span class="muted">{{ t('Taille des icônes') }}</span>
            <div class="tabs"><button v-for="z in ['s', 'm', 'l']" :key="z" class="tab" :class="{ active: store.desk.iconSize === z }" @click="saveDesk({ iconSize: z })">{{ { s: t('Petites'), m: t('Moyennes'), l: t('Grandes') }[z] }}</button></div>
            <span class="muted">{{ t('Widgets') }}</span>
            <div class="tabs"><button v-for="z in ['left', 'right']" :key="z" class="tab" :class="{ active: store.desk.widgetsSide === z }" @click="saveDesk({ widgetsSide: z })">{{ z === 'left' ? t('à gauche') : t('à droite') }}</button></div>
            <label class="check"><input type="checkbox" :checked="store.desk.labels" @change="saveDesk({ labels: $event.target.checked })" />{{ t('Noms sous les icônes') }}</label>
          </div>
          <div class="row wrap small">
            <span class="muted">{{ t('Ouvrir les applis') }}</span>
            <div class="tabs"><button v-for="z in ['window', 'tab']" :key="z" class="tab" :class="{ active: (store.desk.openMode || 'window') === z }" @click="saveDesk({ openMode: z })">{{ z === 'window' ? t('dans une fenêtre du bureau') : t('dans un nouvel onglet') }}</button></div>
          </div>
          <div class="tiny faint">{{ t('Pour ranger ou masquer des icônes : clic droit sur le bureau › « Personnaliser le bureau ».') }}</div>
          <div class="row wrap">
            <button class="btn sm" @click="resetLook">{{ t('Revenir à l’apparence par défaut') }}</button>
            <button v-if="isAdmin" class="btn sm" @click="setDefaultLook">{{ t('Utiliser mon apparence par défaut pour tous') }}</button>
          </div>
        </div>
      </template>

      <!-- COMPTE -->
      <template v-if="sec === 'account'">
        <h2>{{ t('Mon compte') }}</h2>
        <div class="card col">
          <h4>{{ t('Langue') }}</h4>
          <div class="tabs"><button class="tab" :class="{ active: lang === 'fr' }" @click="changeLang('fr')">Français</button><button class="tab" :class="{ active: lang === 'en' }" @click="changeLang('en')">English</button></div>
        </div>
        <div class="card form cols-3">
          <h4 class="span-all">{{ t('Changer le mot de passe') }}</h4>
          <div class="field"><label>{{ t('Actuel') }}</label><input class="input" type="password" v-model="pw.old" autocomplete="current-password" /></div>
          <div class="field"><label>{{ t('Nouveau') }}</label><input class="input" type="password" v-model="pw.new" autocomplete="new-password" /></div>
          <div class="field"><label>&nbsp;</label><button class="btn primary" :disabled="!pw.old || pw.new.length < 8" @click="changePw">{{ t('Changer') }}</button></div>
        </div>
        <div class="card col">
          <h4>{{ t('Double authentification (2FA)') }}</h4>
          <template v-if="store.user.totp_enabled">
            <div class="notice ok small"><ShieldCheck :size="16" />{{ t('La double authentification est active sur votre compte.') }}</div>
            <div class="row"><input class="input code" v-model.trim="code" maxlength="6" placeholder="000000" /><button class="btn danger" @click="disable2fa">{{ t('Désactiver') }}</button></div>
          </template>
          <template v-else-if="totp">
            <div class="small">{{ t('Scannez ce QR code avec Google Authenticator, Microsoft Authenticator, Aegis, 2FAS…') }}</div>
            <div class="row wrap" style="align-items: flex-start"><img :src="qr" width="180" height="180" class="qr" alt="QR" /><div class="col"><span class="tiny muted">{{ t('ou entrez la clé') }}</span><code class="mono">{{ totp.secret }}</code>
              <div class="row"><input class="input code" v-model.trim="code" maxlength="6" placeholder="000000" /><button class="btn primary" @click="enable2fa">{{ t('Activer') }}</button></div></div></div>
          </template>
          <template v-else>
            <span class="small muted">{{ t('Protégez votre compte avec un code à 6 chiffres sur votre téléphone en plus du mot de passe.') }}</span>
            <button class="btn primary" style="width: fit-content" @click="setup2fa"><ShieldCheck :size="15" />{{ t('Configurer la 2FA') }}</button>
          </template>
        </div>
      </template>

      <!-- MISES À JOUR -->
      <template v-if="sec === 'update'">
        <h2>{{ t('Mises à jour') }}</h2>
        <div class="card col">
          <div class="row between wrap">
            <div><b>nasbyoni {{ upd?.current || info?.version }}</b>
              <div class="tiny muted">{{ t('Partition active : {s}', { s: upd?.slot || info?.slot }) }}<template v-if="upd?.checked_at"> · {{ t('vérifié le {d}', { d: date(upd.checked_at) }) }}</template></div></div>
            <button class="btn" :disabled="checking" @click="check"><span v-if="checking" class="spinner"></span><RefreshCw v-else :size="14" />{{ t('Rechercher') }}</button>
          </div>
          <div v-if="upd && upd.error" class="notice warn small"><AlertTriangle :size="16" />{{ upd.error }}</div>
          <div v-else-if="upd && upd.available" class="card col newver">
            <div class="row between wrap"><b class="big">{{ t('Version {v} disponible', { v: upd.latest }) }}</b>
              <a v-if="upd.html_url" :href="upd.html_url" target="_blank" rel="noopener" class="small">{{ t('Voir sur GitHub') }}</a></div>
            <pre v-if="upd.notes" class="notes">{{ upd.notes }}</pre>
            <div class="upd-opts">
              <div class="card col" :class="{ dis: !upd.app }">
                <b><Zap :size="15" /> {{ t('Mise à jour rapide') }}</b>
                <span class="small muted">{{ t('Interface web, API, boutique et scripts. Sans redémarrage, en quelques secondes.') }}</span>
                <span v-if="upd.app" class="tiny faint">{{ bytes(upd.app.size) }}</span>
                <button class="btn primary" :disabled="!upd.app" @click="apply('app')">{{ upd.app ? t('Installer maintenant') : t('Non fournie dans cette version') }}</button>
              </div>
              <div class="card col" :class="{ dis: !upd.system }">
                <b><Layers :size="15" /> {{ t('Mise à jour complète du système') }}</b>
                <span class="small muted">{{ t('Debian, noyau, pilotes et nasbyoni. Installée sur l’autre partition (A/B), un redémarrage, retour automatique en cas de problème.') }}</span>
                <span v-if="upd.system" class="tiny faint">{{ bytes(upd.system.size) }}</span>
                <button class="btn" :disabled="!upd.system" @click="apply('system')">{{ upd.system ? t('Installer') : t('Non fournie dans cette version') }}</button>
              </div>
            </div>
          </div>
          <div v-else-if="upd && upd.checked_at" class="notice ok small"><CheckCircle2 :size="16" />{{ t('Le système est à jour.') }}</div>
          <div class="row wrap">
            <button class="btn sm" @click="rollback('app')"><Undo2 :size="14" />{{ t('Annuler la dernière mise à jour rapide') }}</button>
            <button class="btn sm" @click="rollback('system')"><Undo2 :size="14" />{{ t('Revenir au système précédent') }}</button>
          </div>
        </div>

        <div class="card col">
          <h4>{{ t('Source des mises à jour') }}</h4>
          <div class="tabs"><button class="tab" :class="{ active: uc.source === 'github' }" @click="uc.source = 'github'"><Github :size="14" /> GitHub</button><button class="tab" :class="{ active: uc.source === 'url' }" @click="uc.source = 'url'">{{ t('Serveur personnel') }}</button></div>
          <div v-if="uc.source === 'github'" class="form cols-2">
            <div class="field"><label>{{ t('Dépôt GitHub') }}</label><input class="input mono" v-model.trim="uc.repo" placeholder="moncompte/nasbyoni" />
              <span class="hint">{{ t('Les releases de ce dépôt sont proposées ici (créées par le workflow « Publier une version »).') }}</span></div>
            <div class="field"><label>{{ t('Jeton d’accès (dépôt privé)') }}</label><input class="input mono" type="password" v-model="uc.token" :placeholder="uc.has_token ? t('enregistré — laisser vide pour le garder') : 'github_pat_…'" autocomplete="off" />
              <span class="hint">{{ t('Jeton « fine-grained » avec l’accès en lecture au contenu du dépôt.') }} <a v-if="uc.has_token" href="#" @click.prevent="uc.token = '-'; saveUc()">{{ t('Effacer') }}</a></span></div>
            <label class="check"><input type="checkbox" v-model="uc.prerelease" />{{ t('Inclure les pré-versions (bêta)') }}</label>
          </div>
          <div v-else class="field"><label>{{ t('Adresse du manifeste') }}</label><input class="input mono" v-model.trim="uc.url" placeholder="https://monserveur/nasbyoni/latest.json" /></div>
          <label class="check"><input type="checkbox" v-model="uc.auto_check" />{{ t('Vérifier automatiquement toutes les 6 heures') }}</label>
          <div class="row"><div class="grow"></div><button class="btn primary sm" @click="saveUc">{{ t('Enregistrer') }}</button></div>
        </div>
        <div class="notice info small"><Info :size="16" /><div>{{ t('Pour publier une mise à jour : poussez votre code sur GitHub puis un tag (git tag v1.0.1 && git push --tags). GitHub Actions construit la release automatiquement. Vos données, apps et VM ne sont jamais touchées et l’OS n’est jamais réinstallé.') }}</div></div>
      </template>

      <NotifyPanel v-if="sec === 'notify'" />
      <DiagPanel v-if="sec === 'diag'" @goto="(x) => (sec = x)" />

      <!-- APPLICATION MOBILE -->
      <template v-if="sec === 'mobile'">
        <h2>{{ t('Application Android') }}</h2>
        <div v-if="inApp" class="card col">
          <div class="row between wrap"><span>{{ t('Vous utilisez l’application nasbyoni {v}.', { v: appVersion }) }}</span><button class="btn sm" @click="changeNas">{{ t('Changer de NAS') }}</button></div>
          <div class="row wrap">
            <span class="badge" :class="paired ? 'ok' : ''">{{ paired ? t('téléphone associé') : t('téléphone non associé') }}</span>
            <button class="btn sm primary" @click="pairPhone"><Link2 :size="14" />{{ paired ? t('Associer à nouveau') : t('Associer ce téléphone') }}</button>
            <button class="btn sm" :disabled="!paired" @click="openBackup"><ImageUp :size="14" />{{ t('Sauvegarde des photos et fichiers') }}</button>
          </div>
          <div class="tiny muted">{{ t('Une fois associé, le téléphone reçoit les alertes du NAS (administrateurs), peut sauvegarder ses photos automatiquement et envoyer des fichiers avec « Partager › Envoyer sur le NAS ».') }}</div>
        </div>
        <div class="mobile-grid">
          <div class="card col qrc">
            <b>1 · {{ t('Installer l’application') }}</b>
            <img v-if="apkQr" :src="apkQr" alt="QR" />
            <a v-if="apkUrl" class="btn sm" :href="apkUrl" target="_blank"><Download :size="14" />nasbyoni.apk</a>
            <span v-else class="tiny muted">{{ t('Le fichier nasbyoni.apk est publié avec chaque version sur la page GitHub Releases de votre dépôt.') }}</span>
            <span class="tiny faint">{{ t('Sur le téléphone, autorisez « Installer des applications inconnues » pour votre navigateur.') }}</span>
          </div>
          <div class="card col qrc">
            <b>2 · {{ t('Se connecter') }}</b>
            <img v-if="nasQr" :src="nasQr" alt="QR" />
            <span class="mono">{{ nasUrl }}</span>
            <span class="tiny faint">{{ t('L’application trouve le NAS toute seule sur le Wi-Fi de la maison. Sinon, saisissez cette adresse.') }}</span>
          </div>
        </div>
        <div class="notice info small"><Info :size="16" />{{ t('Envoi de photos et fichiers depuis le téléphone, téléchargements, lecture des vidéos, apps et VM : tout fonctionne comme sur l’ordinateur. Hors de chez vous, installez Tailscale ou ZeroTier depuis la boutique d’apps.') }}</div>
      </template>

      <!-- JOURNAUX -->
      <template v-if="sec === 'logs'">
        <div class="toolbar"><h2>{{ t('Journaux système') }}</h2><div class="grow"></div>
          <select class="select" style="width: 220px" v-model="unit" @change="loadLogs"><option value="">{{ t('Tout le système') }}</option><option v-for="u in units" :key="u" :value="u">{{ u }}</option></select>
          <button class="btn sm" @click="loadLogs"><RefreshCw :size="14" /></button></div>
        <pre class="log" style="flex: 1; min-height: 300px">{{ logs }}</pre>
      </template>
    </section>
  </div>
</template>

<script setup>
import { computed, onMounted, reactive, ref } from 'vue'
import QRCode from 'qrcode'
import { Smartphone, BellRing, Link2, ImageUp, ImagePlus, Stethoscope } from 'lucide-vue-next'
import NotifyPanel from './settings/NotifyPanel.vue'
import DiagPanel from './settings/DiagPanel.vue'
import { Settings2, Palette, UserCog, Download, ScrollText, ShieldCheck, RefreshCw, Info, Undo2, Zap, Layers, Github, AlertTriangle, CheckCircle2 } from 'lucide-vue-next'
import { api, bytes, date, upload } from '../api'
import { store, toast, toastError, pollJobsSoon, waitJob, saveDesk } from '../store'
const widgetList = [{ k: 'clock', n: 'Horloge' }, { k: 'system', n: 'Système' }, { k: 'storage', n: 'Stockage' }, { k: 'network', n: 'Réseau' }]
import { t, lang, setLang } from '../i18n'

const props = defineProps({ section: String })
const sections = [
  { id: 'general', label: 'Général', icon: Settings2, admin: true },
  { id: 'look', label: 'Apparence', icon: Palette },
  { id: 'account', label: 'Mon compte', icon: UserCog },
  { id: 'update', label: 'Mises à jour', icon: Download, admin: true },
  { id: 'notify', label: 'Notifications', icon: BellRing, admin: true },
  { id: 'diag', label: 'Diagnostic', icon: Stethoscope, admin: true },
  { id: 'logs', label: 'Journaux', icon: ScrollText, admin: true },
  { id: 'mobile', label: 'Application mobile', icon: Smartphone },
]
const isAdmin = computed(() => store.user.role === 'admin')
const visible = computed(() => sections.filter((s) => !s.admin || isAdmin.value))
const sec = ref(isAdmin.value ? 'general' : 'look')
const info = ref(null)
const hostname = ref(store.hostname)
const tz = ref('')
const tzs = ref([])
const walls = ['aurora', 'sunset', 'ocean', 'forest', 'graphite', 'dawn']
const accents = ['#7c5cff', '#00a3ff', '#00c9a7', '#2fd18b', '#ffb547', '#ff7a59', '#ff4d6d', '#e056fd']
const customWall = ref('')
const pw = reactive({ old: '', new: '' })
const totp = ref(null)
const qr = ref('')
const code = ref('')
const upd = ref(store.update)
const uc = reactive({ source: 'github', repo: '', token: '', has_token: false, prerelease: false, url: '', auto_check: true })
const checking = ref(false)
const logs = ref('')
const unit = ref('nasbyoni-api')
const units = ['nasbyoni-api', 'docker', 'libvirtd', 'smbd', 'nfs-server', 'NetworkManager', 'mdmonitor', 'nasbyoni-webdav', 'vsftpd', 'ssh']

function go(id) { sec.value = id; if (id === 'logs') loadLogs(); if (id === 'update') { loadUc(); if (!upd.value) check() } }
async function saveHostname() { try { await api.put('/system/hostname', { hostname: hostname.value }); store.hostname = hostname.value; toast(t('Nom enregistré'), 'success') } catch (e) { toastError(e) } }
async function saveTz() { try { await api.put('/system/timezone', { timezone: tz.value }); toast(t('Fuseau horaire enregistré'), 'success') } catch (e) { toastError(e) } }
function setUi(k, v) { saveDesk({ [k]: v }) }
async function setDefaultLook() {
  const b = { wallpaper: store.settings.wallpaper, theme: store.settings.theme, accent: store.settings.accent }
  if (String(b.wallpaper).startsWith('/api/auth/wallpaper')) return toast(t('Un fond envoyé depuis l’ordinateur reste personnel : choisissez un fond prédéfini ou une adresse https pour tout le monde.'))
  try { await api.put('/system/settings', b); store.globalSettings = { ...store.globalSettings, ...b }; toast(t('Apparence par défaut enregistrée'), 'success') } catch (e) { toastError(e) }
}
async function uploadWall(ev) {
  const f = ev.target.files[0]
  if (!f) return
  try { const r = await upload('/auth/wallpaper', [f]); saveDesk({ wallpaper: r.url }) } catch (e) { toastError(e) }
}
function resetLook() { saveDesk({ wallpaper: null, theme: null, accent: null }); store.settings.wallpaper = store.globalSettings?.wallpaper || 'aurora'; store.settings.theme = store.globalSettings?.theme || 'dark'; store.settings.accent = store.globalSettings?.accent || '#7c5cff' }
function changeLang(l) { setLang(l); api.put('/auth/prefs', { lang: l }).catch(() => {}); store.user.lang = l }
async function changePw() { try { await api.post('/auth/password', pw); pw.old = ''; pw.new = ''; toast(t('Mot de passe changé'), 'success') } catch (e) { toastError(e) } }
async function setup2fa() { try { totp.value = await api.post('/auth/2fa/setup'); qr.value = await QRCode.toDataURL(totp.value.otpauth_url, { margin: 1, width: 360 }) } catch (e) { toastError(e) } }
async function enable2fa() { try { await api.post('/auth/2fa/enable', { code: code.value }); store.user.totp_enabled = true; totp.value = null; code.value = ''; toast(t('2FA activée'), 'success') } catch (e) { toastError(e) } }
async function disable2fa() { try { await api.post('/auth/2fa/disable', { code: code.value }); store.user.totp_enabled = false; code.value = ''; toast(t('2FA désactivée'), 'success') } catch (e) { toastError(e) } }
async function check() { checking.value = true; try { upd.value = await api.get('/system/update/check'); store.update = upd.value } catch (e) { toastError(e) } finally { checking.value = false } }
async function apply(kind) {
  const msg = kind === 'app' ? t('Installer la mise à jour rapide {v} ?', { v: upd.value.latest }) : t('Installer la version {v} du système ? (un redémarrage sera nécessaire)', { v: upd.value.latest })
  if (!confirm(msg)) return
  try {
    const r = await api.post('/system/update/apply', { kind })
    toast(t('Mise à jour en cours, suivez la progression dans les tâches'), 'success')
    pollJobsSoon()
    await waitJob(r.job)
    if (kind === 'app') setTimeout(() => location.reload(), 6000)
  } catch (e) { toastError(e) }
}
async function rollback(kind) {
  const msg = kind === 'app' ? t('Restaurer la version précédente de l’interface ?') : t('Revenir à la version précédente au prochain redémarrage ?')
  if (!confirm(msg)) return
  try { const r = await api.post('/system/update/rollback', { kind }); toast(t(r.message), 'success'); if (kind === 'app') setTimeout(() => location.reload(), 6000) } catch (e) { toastError(e) }
}
async function loadUc() { try { Object.assign(uc, await api.get('/system/update/config'), { token: '' }) } catch { /* */ } }
async function saveUc() {
  try { await api.put('/system/update/config', uc); uc.token = ''; toast(t('Source enregistrée'), 'success'); await loadUc(); check() } catch (e) { toastError(e) }
}
async function loadLogs() { try { logs.value = (await api.get(`/system/logs?lines=400${unit.value ? '&unit=' + unit.value : ''}`)).text } catch (e) { logs.value = e.message } }

const inApp = !!window.NasbyoniApp
const appVersion = inApp ? window.NasbyoniApp.version() : ''
const changeNas = () => window.NasbyoniApp && window.NasbyoniApp.changeServer()
const paired = ref(inApp && window.NasbyoniApp.isPaired ? window.NasbyoniApp.isPaired() : false)
async function pairPhone() {
  try {
    const r = await api.post('/notify/devices', { name: window.NasbyoniApp.deviceName ? window.NasbyoniApp.deviceName() : 'Téléphone' })
    window.NasbyoniApp.registerPush(r.token, String(r.since))
    setTimeout(() => (paired.value = window.NasbyoniApp.isPaired()), 1500)
    toast(t('Téléphone associé'), 'success')
  } catch (e) { toastError(e) }
}
const openBackup = () => window.NasbyoniApp.openPhoneBackup && window.NasbyoniApp.openPhoneBackup()
const nasUrl = `${location.protocol}//${location.host}`
const apkUrl = computed(() => (uc.repo ? `https://github.com/${uc.repo}/releases/latest/download/nasbyoni.apk` : ''))
const apkQr = ref('')
const nasQr = ref('')
async function makeQrs() {
  try { nasQr.value = await QRCode.toDataURL(nasUrl, { margin: 1, width: 240 }) } catch { /* */ }
  if (isAdmin.value && !uc.repo) await loadUc()
  if (apkUrl.value) try { apkQr.value = await QRCode.toDataURL(apkUrl.value, { margin: 1, width: 240 }) } catch { /* */ }
}
onMounted(async () => {
  if (props.section) go(props.section)
  makeQrs()
  try {
    info.value = await api.get('/system/info')
    tz.value = info.value.timezone
    hostname.value = info.value.hostname
  } catch { /* */ }
  if (isAdmin.value) api.get('/system/timezones').then((z) => (tzs.value = z)).catch(() => {})
})
</script>

<style scoped>
.mobile-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(240px, 1fr)); gap: 12px; }
.qrc { align-items: center; text-align: center; gap: 10px; }
.qrc img { width: 180px; height: 180px; border-radius: 12px; background: #fff; padding: 6px; }
.kv { display: grid; grid-template-columns: 200px 1fr; gap: 12px; padding: 7px 0; border-bottom: 1px solid var(--border); }
.kv > span { color: var(--muted); }
.walls { display: grid; grid-template-columns: repeat(auto-fill, minmax(130px, 1fr)); gap: 10px; }
.wall { height: 80px; border-radius: 12px; border: 2px solid transparent; cursor: pointer; }
.wall.sel { border-color: var(--accent); box-shadow: 0 0 0 3px color-mix(in srgb, var(--accent) 30%, transparent); }
.swatch { width: 32px; height: 32px; border-radius: 50%; border: 2px solid transparent; cursor: pointer; }
.swatch.sel { border-color: var(--text); }
input[type='color'] { width: 40px; height: 34px; border: none; background: none; cursor: pointer; }
.code { width: 140px; text-align: center; letter-spacing: 0.3em; font-family: var(--mono); }
.qr { border-radius: 12px; background: #fff; padding: 6px; }
.pre { white-space: pre-wrap; }
.newver { border-color: color-mix(in srgb, var(--ok) 40%, transparent); background: color-mix(in srgb, var(--ok) 7%, transparent); }
.big { font-size: 16px; }
.notes { max-height: 220px; overflow: auto; font-family: var(--font); font-size: 13px; line-height: 1.55; color: var(--muted); white-space: pre-wrap; }
.upd-opts { display: grid; grid-template-columns: repeat(auto-fit, minmax(260px, 1fr)); gap: 10px; }
.upd-opts .dis { opacity: .55; }
.upd-opts b { display: inline-flex; gap: 6px; align-items: center; }
@media (max-width: 760px) { .kv { grid-template-columns: 1fr; } }
</style>

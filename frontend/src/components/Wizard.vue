<template>
  <div class="wz-back">
    <div class="wz glass">
      <div class="row between">
        <div class="row" style="gap: 10px"><Sparkles :size="22" style="color: var(--accent)" /><b>{{ t('Assistant de démarrage') }}</b></div>
        <button class="btn sm ghost" @click="finish(true)">{{ t('Passer') }}</button>
      </div>
      <div class="dots"><span v-for="(s, i) in steps" :key="s" :class="{ on: i <= step }"></span></div>

      <!-- 0 : bienvenue -->
      <div v-if="step === 0" class="col body">
        <h2>{{ t('Votre NAS est prêt 🎉') }}</h2>
        <p class="muted">{{ t('En quelques questions, on crée un compte pour la famille ou l’équipe, on prépare les disques et les dossiers partagés, et on règle les alertes. Tout reste modifiable ensuite dans les Paramètres.') }}</p>
        <p class="tiny faint">{{ t('« Passer » ferme l’assistant et laisse tout tel quel.') }}</p>
      </div>

      <!-- 1 : utilisateur -->
      <div v-if="step === 1" class="col body">
        <h3>{{ t('Un compte pour tous les jours') }}</h3>
        <p class="small muted">{{ t('Gardez le compte administrateur pour la gestion, et utilisez un compte normal pour vos fichiers (ordinateurs, téléphone, SMB). Laissez vide pour ne pas en créer.') }}</p>
        <div class="form cols-2">
          <div class="field"><label>{{ t("Nom d'utilisateur") }}</label><input class="input" :value="u.username" @input="u.username = $event.target.value.toLowerCase().replace(/\s/g, '')" autocapitalize="none" spellcheck="false" autocomplete="off" placeholder="marie" /></div>
          <div class="field"><label>{{ t('Mot de passe') }}</label><input class="input" type="password" v-model="u.password" autocomplete="new-password" /></div>
        </div>
        <div v-if="madeUser" class="notice ok small">{{ t('Compte « {u} » créé.', { u: madeUser }) }}</div>
      </div>

      <!-- 2 : stockage -->
      <div v-if="step === 2" class="col body">
        <h3>{{ t('Les disques') }}</h3>
        <div v-if="loadingDisks" class="row"><span class="spinner"></span></div>
        <template v-else-if="pools.length">
          <p class="small muted">{{ t('Un volume existe déjà :') }} <b>{{ pools.map((p) => p.name).join(', ') }}</b>. {{ t('Rien à faire ici.') }}</p>
        </template>
        <template v-else-if="!free.length">
          <p class="small muted">{{ t('Aucun disque en plus du disque système : vos données iront sur le disque système (/DATA). Vous pourrez ajouter des disques plus tard dans Stockage.') }}</p>
        </template>
        <template v-else>
          <p class="small muted">{{ t('{n} disque(s) libre(s) trouvé(s) :', { n: free.length }) }}</p>
          <div class="col" style="gap: 4px">
            <label v-for="d in free" :key="d.path" class="check"><input type="checkbox" :value="d.path" v-model="sel" @change="advise" />
              <HardDrive :size="15" /> {{ d.model || d.name }} · {{ bytes(d.size) }} <span class="faint tiny">{{ d.kind.toUpperCase() }}</span></label>
          </div>
          <div v-if="opts.length" class="col" style="gap: 6px">
            <button v-for="o in opts.filter((o) => o.possible !== false)" :key="o.label" class="card hover opt" :class="{ sel: choice === o }" @click="choice = o">
              <div class="row between"><b>{{ o.label }}</b><span v-if="o.recommended" class="badge ok">{{ t('conseillé') }}</span></div>
              <div class="tiny muted">{{ t('Espace utile {s}', { s: bytes(o.usable) }) }} · {{ o.tolerance }}</div>
            </button>
          </div>
          <div class="notice warn small">{{ t('Les disques choisis seront entièrement effacés.') }}</div>
        </template>
        <div v-if="madePool" class="notice ok small">{{ t('Création du volume lancée : suivez-la dans Stockage.') }}</div>
      </div>

      <!-- 3 : partages -->
      <div v-if="step === 3" class="col body">
        <h3>{{ t('Dossiers partagés') }}</h3>
        <p v-if="shares.length" class="small muted">{{ t('Déjà partagés :') }} <b>{{ shares.map((s) => s.name).join(', ') }}</b></p>
        <label v-if="!shares.find((s) => s.name === 'Partage')" class="check"><input type="checkbox" v-model="sh.common" />{{ t('Créer « Partage », un dossier commun à tous les comptes (Windows, Mac, Linux)') }}</label>
        <label v-if="!shares.find((s) => s.timemachine)" class="check"><input type="checkbox" v-model="sh.tm" />{{ t('Créer « TimeMachine » pour sauvegarder les Mac') }}</label>
        <p class="tiny faint">{{ t('Chaque partage a une corbeille : un fichier supprimé reste récupérable 30 jours.') }}</p>
      </div>

      <!-- 4 : alertes -->
      <div v-if="step === 4" class="col body">
        <h3>{{ t('Être prévenu') }}</h3>
        <p class="small muted">{{ t('Disque qui lâche, SMART dégradé, disque trop chaud, mise à jour disponible… Choisissez où recevoir les alertes (facultatif).') }}</p>
        <div class="field"><label>Discord <span class="faint">({{ t('adresse du webhook') }})</span></label><input class="input mono" v-model.trim="nt.discord" placeholder="https://discord.com/api/webhooks/…" /></div>
        <div class="field"><label>ntfy <span class="faint">({{ t('nom du sujet, notifications sur téléphone') }})</span></label><input class="input mono" v-model.trim="nt.ntfy" :placeholder="'nasbyoni-' + rnd" /></div>
        <p class="tiny faint">{{ t('L’e-mail et l’appli Android se règlent dans Paramètres › Notifications.') }}</p>
      </div>

      <!-- 5 : fin -->
      <div v-if="step === 5" class="col body">
        <h2>{{ t('C’est terminé !') }}</h2>
        <p class="muted">{{ t('Idées pour la suite : installez des applis depuis la Boutique (Jellyfin, Immich, Nextcloud…), activez l’accès à distance, ou installez l’appli Android depuis Paramètres › Application mobile.') }}</p>
      </div>

      <div v-if="error" class="notice danger small">{{ error }}</div>
      <div class="row between">
        <button class="btn ghost" :disabled="step === 0 || busy" @click="step--">{{ t('Retour') }}</button>
        <button class="btn primary" :disabled="busy" @click="next"><span v-if="busy" class="spinner"></span>{{ step === 5 ? t('Terminer') : t('Suivant') }}</button>
      </div>
    </div>
  </div>
</template>

<script setup>
import { computed, reactive, ref } from 'vue'
import { Sparkles, HardDrive } from 'lucide-vue-next'
import { api, bytes } from '../api'
import { store, toast, pollJobsSoon } from '../store'
import { t } from '../i18n'

const steps = [0, 1, 2, 3, 4, 5]
const step = ref(0)
const busy = ref(false)
const error = ref('')
const rnd = Math.random().toString(36).slice(2, 8)
const u = reactive({ username: '', password: '' })
const madeUser = ref('')
const disks = ref([])
const pools = ref([])
const loadingDisks = ref(false)
const sel = ref([])
const opts = ref([])
const choice = ref(null)
const madePool = ref(false)
const shares = ref([])
const sh = reactive({ common: true, tm: false })
const nt = reactive({ discord: '', ntfy: '' })
const free = computed(() => disks.value.filter((d) => !d.system && !d.pool && !d.removable && d.kind !== 'usb'))

async function advise() {
  choice.value = null
  opts.value = []
  if (!sel.value.length) return
  const r = await api.post('/storage/advisor', { devices: sel.value })
  opts.value = r.options
  choice.value = r.options.find((o) => o.recommended) || null
}

async function enter(n) {
  if (n === 2 && !disks.value.length) {
    loadingDisks.value = true
    try {
      ;[disks.value, pools.value] = await Promise.all([api.get('/storage/disks'), api.get('/storage/pools')])
      sel.value = free.value.map((d) => d.path)
      await advise()
    } catch {} finally { loadingDisks.value = false }
  }
  if (n === 3) {
    try { shares.value = (await api.get('/shares')).shares || [] } catch {}
  }
}

async function next() {
  error.value = ''
  busy.value = true
  try {
    if (step.value === 1 && u.username && !madeUser.value) {
      await api.post('/users', { username: u.username, password: u.password, role: 'user' })
      madeUser.value = u.username
    }
    if (step.value === 2 && !pools.value.length && free.value.length && choice.value && sel.value.length && !madePool.value) {
      if (!confirm(t('Effacer {n} disque(s) et créer le volume « {l} » ?', { n: sel.value.length, l: choice.value.label }))) { busy.value = false; return }
      await api.post('/storage/pools', { name: 'Donnees', kind: choice.value.kind, level: choice.value.level, devices: sel.value, fs: 'ext4' })
      madePool.value = true
      pollJobsSoon()
    }
    if (step.value === 3) {
      const data = (await api.get('/files/roots')).find((r) => r.kind === 'system')?.path || '/DATA'
      const base = pools.value[0]?.mountpoint || data
      const users = madeUser.value ? [madeUser.value, store.user.username] : []
      if (sh.common && !shares.value.find((s) => s.name === 'Partage'))
        await api.put('/shares/Partage', { name: 'Partage', path: base + '/Partage', smb: true, nfs: false, webdav: false, ftp: false, guest: false, timemachine: false, recycle: true, ro_users: [], rw_users: [], nfs_clients: '*' })
      if (sh.tm && !shares.value.find((s) => s.timemachine))
        await api.put('/shares/TimeMachine', { name: 'TimeMachine', path: base + '/TimeMachine', smb: true, nfs: false, webdav: false, ftp: false, guest: false, timemachine: true, recycle: false, ro_users: [], rw_users: users, nfs_clients: '*' })
    }
    if (step.value === 4 && (nt.discord || nt.ntfy)) {
      const c = (await api.get('/notify/config')).config
      if (nt.discord) c.discord = { ...c.discord, enabled: true, webhook: nt.discord }
      if (nt.ntfy) c.ntfy = { ...c.ntfy, enabled: true, topic: nt.ntfy, server: c.ntfy?.server || 'https://ntfy.sh' }
      await api.put('/notify/config', c)
    }
    if (step.value === 5) return finish(false)
    step.value++
    enter(step.value)
  } catch (e) { error.value = e.message } finally { busy.value = false }
}

async function finish(skipped) {
  try { await api.post('/setup/wizard') } catch {}
  store.wizardDone = true
  if (!skipped) toast(t('Configuration terminée'), 'success')
}
</script>

<style scoped>
.wz-back { position: fixed; inset: 0; z-index: 900; background: rgba(0, 0, 0, 0.45); display: flex; align-items: center; justify-content: center; padding: 16px; }
.wz { width: min(600px, 100%); max-height: 92vh; overflow: auto; padding: 22px; border-radius: 22px; display: flex; flex-direction: column; gap: 14px; }
.body { gap: 10px; min-height: 200px; }
.body h2, .body h3 { margin: 0; }
.dots { display: flex; gap: 6px; }
.dots span { flex: 1; height: 4px; border-radius: 4px; background: var(--panel-2); }
.dots span.on { background: var(--accent); }
.opt { text-align: left; padding: 10px 12px; }
.opt.sel { border-color: var(--accent); background: color-mix(in srgb, var(--accent) 12%, transparent); }
</style>

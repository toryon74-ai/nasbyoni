<template>
  <Modal :title="t('Installer une VM en 1 clic')" width="min(760px,96vw)" @close="$emit('close')">
    <div class="tpls">
      <button v-for="tp in list" :key="tp.id" class="card hover tpl" :class="{ sel: cur && cur.id === tp.id }" @click="pick(tp)">
        <div class="logo" :style="{ background: colors[tp.id] }">{{ initials[tp.id] }}</div>
        <b>{{ tp.label }}</b>
        <span class="tiny muted">{{ t(tp.note) }}</span>
      </button>
    </div>
    <template v-if="cur">
      <div class="field"><label>{{ t('Source de l’installation') }}</label>
        <div class="row wrap" style="gap: 6px">
          <button v-for="s in cur.sources" :key="s" class="btn sm" :class="{ primary: f.source === s }" @click="f.source = s">
            <component :is="srcIcon[s]" :size="14" />{{ t(srcLabel[s]) }}</button>
        </div>
      </div>
      <div v-if="f.source === 'iso' || f.source === 'img'" class="field">
        <label>{{ f.source === 'iso' ? t('ISO sur le NAS') : t('Image disque sur le NAS (.img, .qcow2, .vmdk, .vdi, .raw, .xz…)') }}</label>
        <select class="select" v-model="f.image"><option value="" disabled>{{ t('Choisir…') }}</option>
          <option v-for="i in files.filter((x) => f.source === 'iso' ? x.kind === 'iso' : x.kind !== 'iso')" :key="i.path" :value="i.path">{{ i.name }} ({{ bytes(i.size) }})</option></select>
        <span v-if="!files.some((x) => f.source === 'iso' ? x.kind === 'iso' : x.kind !== 'iso')" class="tiny warn-text">{{ t('Aucun fichier : ajoutez-le dans le gestionnaire d’ISO (envoi depuis le PC ou téléchargement).') }}</span>
        <span v-if="cur.id === 'win11' || cur.id === 'win10'" class="tiny faint">{{ t('ISO officielle : microsoft.com/software-download') }}</span>
      </div>
      <div v-if="f.source === 'url'" class="field">
        <label>{{ t('Adresse de l’ISO ou de l’image') }}</label>
        <input class="input mono" v-model.trim="f.url" placeholder="https://…/systeme.iso  ou  …/image.qcow2  ou  …/image.img.xz" />
        <span class="tiny faint">{{ t('Le fichier est téléchargé sur le NAS (gardé pour les prochaines fois), décompressé si besoin (.xz, .gz, .zip…), puis l’installation démarre.') }}</span>
      </div>
      <div v-if="f.source === 'auto'" class="notice info small"><Download :size="16" />{{ cur.id === 'mint' ? t('La dernière version de Linux Mint est téléchargée depuis le miroir officiel et vérifiée.') : t('L’image cloud officielle est téléchargée et son empreinte vérifiée.') }}</div>
      <div class="form cols-2">
        <div class="field"><label>{{ t('Nom de la VM') }}</label><input class="input mono" v-model.trim="f.name" /></div>
        <div class="field"><label>{{ t('Réseau') }}</label>
          <select class="select" v-model="f.network"><option value="bridged">{{ t('Sur mon réseau (IP donnée par ma box)') }}</option><option value="nat">{{ t('NAT (isolée, accès Internet seulement)') }}</option></select></div>
        <template v-if="cur.needs_user">
          <div class="field"><label>{{ t('Identifiant') }}</label><input class="input" v-model.trim="f.username" :placeholder="cur.os === 'windows' ? 'Jean' : 'jean'" autocomplete="off" /></div>
          <div class="field"><label>{{ t('Mot de passe') }}</label><input class="input" type="password" v-model="f.password" autocomplete="new-password" />
            <span class="tiny" :class="f.password && f.password.length < 6 ? 'danger-text' : 'faint'">{{ t('6 caractères minimum') }}<template v-if="f.password && f.password.length < 6"> ({{ f.password.length }}/6)</template></span></div>
        </template>
        <div v-if="cur.id === 'mint'" class="field"><label>{{ t('Bureau') }}</label>
          <select class="select" v-model="f.edition"><option value="cinnamon">Cinnamon</option><option value="xfce">Xfce ({{ t('léger') }})</option><option value="mate">MATE</option></select></div>
        <template v-if="cur.os === 'windows'">
          <div class="field"><label>{{ t('Édition') }}</label>
            <select class="select" v-model="f.edition"><option v-for="e in ['Pro', 'Home', 'Education']" :key="e" :value="`${cur.label} ${e}`">{{ cur.label }} {{ e }}</option></select></div>
          <div class="field"><label>{{ t('Clé de produit') }} <span class="faint">({{ t('facultatif') }})</span></label><input class="input mono" v-model.trim="f.product_key" placeholder="XXXXX-XXXXX-XXXXX-XXXXX-XXXXX" /></div>
        </template>
        <div class="field"><label>{{ t('Mémoire') }} : {{ (f.memory_mb / 1024).toFixed(1) }} Go</label><input type="range" :min="cur.min_ram" :max="memMax" step="512" v-model.number="f.memory_mb" />
          <span v-if="mem.total_mb" class="tiny" :class="f.memory_mb > mem.available_mb ? 'danger-text' : 'faint'">{{ t('NAS : {a} Go libres sur {t} Go', { a: (mem.available_mb / 1024).toFixed(1), t: (mem.total_mb / 1024).toFixed(1) }) }}</span></div>
        <div class="field"><label>{{ t('Processeurs') }} : {{ f.cores }}</label><input type="range" min="1" max="16" v-model.number="f.cores" /></div>
        <div class="field"><label>{{ t('Disque (Go)') }}</label><input class="input" type="number" :min="cur.min_disk" v-model.number="f.disk_gb" /></div>
        <div class="field"><label>{{ t('Langue / clavier') }}</label>
          <select class="select" v-model="f.locale"><option value="fr-FR">Français (France)</option><option value="fr-BE">Français (Belgique)</option><option value="fr-CH">Français (Suisse)</option><option value="fr-CA">Français (Canada)</option><option value="en-US">English (US)</option><option value="en-GB">English (UK)</option><option value="de-DE">Deutsch</option><option value="es-ES">Español</option><option value="it-IT">Italiano</option></select></div>
        <div v-if="cur.os === 'linux' && cur.needs_user" class="field span-2"><label>{{ t('Clé SSH publique') }} <span class="faint">({{ t('facultatif') }})</span></label><input class="input mono" v-model.trim="f.ssh_key" placeholder="ssh-ed25519 AAAA…" /></div>
        <label class="check span-2"><input type="checkbox" v-model="f.autostart" />{{ t('Démarrer automatiquement avec le NAS') }}</label>
      </div>
      <div class="notice info small"><Info :size="16" />
        <span v-if="cur.os === 'windows'">{{ t('Tout est automatique : partitionnement, compte local (sans compte Microsoft), pilotes VirtIO, agent invité, Bureau à distance activé. Vous pouvez suivre l’installation dans la console de la VM.') }}</span>
        <span v-else-if="cur.id === 'other'">{{ t('ISO : la VM démarre dessus et vous installez le système dans sa console. Image disque : elle est copiée dans la VM et démarre directement.') }}</span>
        <span v-else-if="f.source === 'iso' || (f.source === 'url' && f.url.toLowerCase().includes('.iso'))">{{ t('Votre ISO est complétée par un fichier de réponses : partitionnement, langue, clavier, compte et mot de passe se font tout seuls.') }}</span>
        <span v-else>{{ t('L’image officielle est téléchargée une fois puis réutilisée. Le mot de passe est chiffré avant d’être transmis à la VM, et le disque de configuration est supprimé une fois l’installation terminée.') }}</span>
      </div>
    </template>
    <template #footer>
      <span v-if="cur && missing" class="small warn-text grow">{{ missing }}</span>
      <button class="btn" @click="$emit('close')">{{ t('Annuler') }}</button>
      <button class="btn primary" :disabled="!cur || busy || !ready" @click="go"><span v-if="busy" class="spinner"></span><Rocket v-else :size="15" />{{ t('Installer') }}</button>
    </template>
  </Modal>
</template>

<script setup>
import { computed, onMounted, reactive, ref } from 'vue'
import { Info, Rocket, Download, Disc3, HardDrive, Link } from 'lucide-vue-next'
import { api, bytes } from '../api'
import { toast, toastError, pollJobsSoon } from '../store'
import { t } from '../i18n'
import Modal from '../components/Modal.vue'

const emit = defineEmits(['close', 'started'])
const list = ref([])
const files = ref([])
const srcLabel = { auto: 'Téléchargement officiel', iso: 'ISO du NAS', img: 'Image disque (.img…)', url: 'Depuis une adresse (URL)' }
const srcIcon = { auto: Download, iso: Disc3, img: HardDrive, url: Link }
const cur = ref(null)
const busy = ref(false)
const f = reactive({ name: '', source: 'auto', image: '', url: '', username: '', password: '', memory_mb: 2048, cores: 2, disk_gb: 20, network: 'bridged', edition: '', product_key: '', locale: 'fr-FR', ssh_key: '', autostart: true })
const colors = { debian13: 'linear-gradient(135deg,#d70a53,#a80030)', ubuntu2404: 'linear-gradient(135deg,#e95420,#c34113)', mint: 'linear-gradient(135deg,#87cf3e,#4b9e1c)', win11: 'linear-gradient(135deg,#00a4ef,#0067b8)', win10: 'linear-gradient(135deg,#0078d7,#004e8c)', other: 'linear-gradient(135deg,#8e9eab,#5f6c7b)' }
const initials = { debian13: 'D', ubuntu2404: 'U', mint: 'M', win11: '⊞', win10: '⊞', other: '?' }
const names = { debian13: 'debian', ubuntu2404: 'ubuntu', mint: 'mint', win11: 'windows11', win10: 'windows10', other: 'vm' }
const mem = ref({ total_mb: 0, available_mb: 0 })
const memMax = computed(() => Math.max(cur.value?.min_ram || 1024, Math.floor((mem.value.total_mb || 32768) / 512) * 512))
const ready = computed(() => !(mem.value.available_mb && f.memory_mb > mem.value.available_mb) && f.name && (!cur.value.needs_user || (f.username && f.password.length >= 6))
  && ((f.source !== 'iso' && f.source !== 'img') || f.image) && (f.source !== 'url' || /^https?:\/\//.test(f.url)))
// ce qui empêche d'installer, dit clairement à côté du bouton
const missing = computed(() => {
  if (!cur.value) return ''
  if (!f.name) return t('Donnez un nom à la VM')
  if ((f.source === 'iso' || f.source === 'img') && !f.image) return t('Choisissez le fichier sur le NAS')
  if (f.source === 'url' && !/^https?:\/\//.test(f.url)) return t('Adresse de téléchargement invalide (https://…)')
  if (cur.value.needs_user && !f.username) return t('Indiquez un identifiant')
  if (cur.value.needs_user && f.password.length < 6) return t('Mot de passe : 6 caractères minimum')
  if (mem.value.available_mb && f.memory_mb > mem.value.available_mb) return t('Pas assez de mémoire libre sur le NAS : baissez la mémoire de la VM')
  return ''
})
function pick(tp) {
  const prevDefault = Object.values(names).includes(f.name) || !f.name
  cur.value = tp
  // mémoire conseillée, sans dépasser ce que le NAS a de libre
  const free = mem.value.available_mb ? Math.floor((mem.value.available_mb - 512) / 512) * 512 : tp.ram
  Object.assign(f, { memory_mb: Math.max(tp.min_ram, Math.min(tp.ram, free)), cores: tp.cores, disk_gb: tp.disk, source: tp.sources[0], image: '' })
  if (prevDefault) f.name = names[tp.id]
  f.edition = tp.id === 'mint' ? 'cinnamon' : tp.os === 'windows' ? `${tp.label} Pro` : ''
  if (f.source === 'iso') { const w = files.value.find((x) => x.kind === 'iso' && (tp.os !== 'windows' || x.name.toLowerCase().includes('win'))); if (w) f.image = w.path }
}
async function go() {
  busy.value = true
  try {
    await api.post('/vms/templates/deploy', { template: cur.value.id, ...f })
    toast(t('Installation lancée : suivez-la dans les notifications'), 'success')
    pollJobsSoon()
    emit('started')
  } catch (e) { toastError(e) } finally { busy.value = false }
}
onMounted(async () => {
  api.get('/system/memory').then((m) => (mem.value = m)).catch(() => {})
  try {
    const r = await api.get('/vms/templates')
    list.value = r.templates
    files.value = r.files
  } catch (e) { toastError(e) }
})
</script>

<style scoped>
.tpls { display: grid; grid-template-columns: repeat(auto-fill, minmax(165px, 1fr)); gap: 10px; }
.tpl { display: flex; flex-direction: column; gap: 6px; text-align: left; font: inherit; color: inherit; }
.logo { width: 40px; height: 40px; border-radius: 10px; display: grid; place-items: center; font-weight: 800; color: #fff; font-size: 18px; }
.sel { border-color: var(--accent) !important; background: color-mix(in srgb, var(--accent) 14%, transparent) !important; }
input[type='range'] { width: 100%; accent-color: var(--accent); }
</style>

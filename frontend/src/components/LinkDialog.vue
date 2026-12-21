<template>
  <Modal :title="t('Lien public pour « {n} »', { n: name })" width="min(520px,96vw)" @close="$emit('close')">
    <div v-if="!enabled" class="card col">
      <b>{{ t('Les liens publics sont désactivés.') }}</b>
      <span class="small muted">{{ isAdmin ? t('Activez-les ici. Vous pourrez les couper à tout moment : tous les liens s’arrêtent alors immédiatement.') : t('Demandez à un administrateur de les activer (Paramètres › Partage public).') }}</span>
      <button v-if="isAdmin" class="btn primary sm" @click="enable"><Globe :size="14" />{{ t('Activer les liens publics') }}</button>
    </div>
    <template v-else-if="!made">
      <div class="small muted">{{ t('Toute personne qui a le lien pourra télécharger cet élément, sans compte. Pour qu’il marche hors de chez vous, le NAS doit être joignable depuis Internet (accès à distance).') }}</div>
      <div class="form cols-2">
        <div class="field span-2"><label>{{ t('Mot de passe') }} <span class="faint">({{ t('facultatif, conseillé') }})</span></label><input class="input" type="text" v-model="f.password" autocomplete="off" /></div>
        <div class="field"><label>{{ t('Expire après') }}</label>
          <select class="select" v-model.number="f.expires_days">
            <option :value="1">{{ t('1 jour') }}</option><option :value="7">{{ t('7 jours') }}</option><option :value="30">{{ t('30 jours') }}</option><option :value="0">{{ t('jamais') }}</option>
          </select></div>
        <div class="field"><label>{{ t('Téléchargements max.') }}</label><input class="input" type="number" min="0" v-model.number="f.max_downloads" :placeholder="t('illimité')" /></div>
      </div>
      <div class="row end"><button class="btn primary" :disabled="busy" @click="create"><Link2 :size="15" />{{ t('Créer le lien') }}</button></div>
    </template>
    <template v-else>
      <div class="card col">
        <div class="row"><input class="input mono" readonly :value="full" @focus="$event.target.select()" /><button class="btn sm primary" @click="copy"><Copy :size="14" />{{ t('Copier') }}</button></div>
        <div class="tiny muted">{{ t('Vous pouvez couper ou supprimer ce lien dans Fichiers › Liens publics.') }}</div>
      </div>
    </template>
  </Modal>
</template>

<script setup>
import { computed, ref } from 'vue'
import { Globe, Link2, Copy } from 'lucide-vue-next'
import Modal from './Modal.vue'
import { api } from '../api'
import { store, toast, toastError } from '../store'
import { t } from '../i18n'

const props = defineProps({ path: String, enabled: Boolean })
const emit = defineEmits(['close', 'enabled'])
const name = computed(() => props.path.split('/').pop())
const isAdmin = store.user.role === 'admin'
const enabled = ref(props.enabled)
const f = ref({ password: '', expires_days: 7, max_downloads: null })
const made = ref(null)
const busy = ref(false)
const full = computed(() => made.value && location.origin + made.value.url)

async function enable() {
  try { await api.put('/links/config', { enabled: true }); enabled.value = true; emit('enabled') } catch (e) { toastError(e) }
}
async function create() {
  busy.value = true
  try { made.value = await api.post('/links', { path: props.path, ...f.value, max_downloads: f.value.max_downloads || null }) } catch (e) { toastError(e) } finally { busy.value = false }
}
async function copy() {
  try { await navigator.clipboard.writeText(full.value); toast(t('Lien copié'), 'success') } catch { toast(full.value) }
}
</script>

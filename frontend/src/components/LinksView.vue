<template>
  <div class="col" style="gap: 12px">
    <div class="row between wrap">
      <div>
        <h3 style="margin: 0">{{ t('Liens publics') }}</h3>
        <div class="tiny muted">{{ t('Pour créer un lien : sélectionnez un fichier ou un dossier puis « Lien public ».') }}</div>
      </div>
      <label v-if="isAdmin" class="row small">
        <span>{{ data.enabled ? t('Liens publics activés') : t('Liens publics désactivés') }}</span>
        <span class="switch"><input type="checkbox" :checked="data.enabled" @change="toggleAll($event.target.checked)" /><span></span></span>
      </label>
    </div>
    <div v-if="!data.enabled" class="card small muted">{{ t('Fonction coupée : aucun lien ne fonctionne (ils réapparaissent si vous la réactivez).') }}</div>
    <div v-if="!data.items.length" class="empty"><Link2 :size="44" />{{ t('Aucun lien public') }}</div>
    <div v-for="l in data.items" :key="l.id" class="card col" style="gap: 6px; padding: 10px 12px">
      <div class="row between wrap">
        <div class="row" style="min-width: 0"><Link2 :size="16" style="color: var(--accent)" /><b class="ellipsis mono small">{{ l.path }}</b></div>
        <span class="badge" :class="{ ok: l.state === 'on', warn: l.state !== 'on' }">{{ stateLabel(l.state) }}</span>
      </div>
      <div class="tiny muted">
        <span v-if="isAdmin">{{ l.owner }} · </span>{{ l.password ? t('protégé par mot de passe') : t('sans mot de passe') }} ·
        {{ l.expires_at ? t('expire {d}', { d: date(l.expires_at) }) : t('sans expiration') }} ·
        {{ t('{n} téléchargement(s)', { n: l.downloads }) }}<span v-if="l.max_downloads"> / {{ l.max_downloads }}</span>
      </div>
      <div class="row wrap">
        <button class="btn sm" @click="copy(l)"><Copy :size="14" />{{ t('Copier le lien') }}</button>
        <button class="btn sm" @click="setOn(l, !l.enabled)"><component :is="l.enabled ? PauseCircle : PlayCircle" :size="14" />{{ l.enabled ? t('Couper') : t('Réactiver') }}</button>
        <button class="btn sm danger" @click="del(l)"><Trash2 :size="14" />{{ t('Supprimer') }}</button>
      </div>
    </div>
  </div>
</template>

<script setup>
import { onMounted, ref } from 'vue'
import { Link2, Copy, Trash2, PauseCircle, PlayCircle } from 'lucide-vue-next'
import { api, date } from '../api'
import { store, toast, toastError } from '../store'
import { t } from '../i18n'

const isAdmin = store.user.role === 'admin'
const data = ref({ enabled: false, items: [] })
const stateLabel = (s) => ({ on: t('actif'), off: t('coupé'), expired: t('expiré'), exhausted: t('limite atteinte') })[s] || s
async function load() { try { data.value = await api.get('/links') } catch (e) { toastError(e) } }
async function toggleAll(v) {
  if (!v && !confirm(t('Couper tous les liens publics ?'))) { load(); return }
  try { await api.put('/links/config', { enabled: v }); load() } catch (e) { toastError(e) }
}
async function setOn(l, v) { try { await api.put('/links/' + l.id, { enabled: v }); load() } catch (e) { toastError(e) } }
async function del(l) {
  if (!confirm(t('Supprimer ce lien ? Les personnes qui l’ont ne pourront plus télécharger.'))) return
  try { await api.del('/links/' + l.id); load() } catch (e) { toastError(e) }
}
async function copy(l) {
  const u = location.origin + l.url
  try { await navigator.clipboard.writeText(u); toast(t('Lien copié'), 'success') } catch { toast(u) }
}
onMounted(load)
</script>

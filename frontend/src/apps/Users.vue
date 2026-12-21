<template>
  <div class="app-main">
    <div class="toolbar"><h2>{{ t('Utilisateurs') }}</h2><div class="grow"></div><button class="btn primary sm" @click="dlg = { username: '', password: '', role: 'user' }"><UserPlus :size="14" />{{ t('Ajouter') }}</button></div>
    <div class="notice info small"><Info :size="16" />{{ t('Chaque utilisateur peut se connecter à l’interface web et aux partages (SMB, FTP, SFTP, WebDAV) avec le même mot de passe.') }}</div>
    <div class="table-wrap"><table class="table">
      <thead><tr><th>{{ t('Utilisateur') }}</th><th>{{ t('Rôle') }}</th><th>2FA</th><th>{{ t('Créé le') }}</th><th></th></tr></thead>
      <tbody><tr v-for="u in users" :key="u.id">
        <td><div class="row"><span class="avatar">{{ u.username[0].toUpperCase() }}</span><b>{{ u.username }}</b><span v-if="u.id === store.user.id" class="badge">{{ t('vous') }}</span></div></td>
        <td><select class="select sm-sel" :value="u.role" :disabled="u.id === store.user.id" @change="(e) => setRole(u, e.target.value)">
          <option value="admin">{{ t('Administrateur') }}</option><option value="user">{{ t('Utilisateur') }}</option><option value="readonly">{{ t('Lecture seule') }}</option></select></td>
        <td><span class="badge" :class="u.totp_enabled ? 'ok' : ''">{{ u.totp_enabled ? t('activée') : t('non') }}</span></td>
        <td class="small muted">{{ date(u.created_at) }}</td>
        <td class="actions">
          <button class="btn sm" @click="resetPw(u)"><KeyRound :size="14" />{{ t('Mot de passe') }}</button>
          <button v-if="u.totp_enabled" class="btn sm" @click="reset2fa(u)">{{ t('Réinit. 2FA') }}</button>
          <button v-if="u.id !== store.user.id" class="btn sm danger icon" @click="remove(u)"><Trash2 :size="14" /></button>
        </td></tr></tbody></table></div>
    <div class="card small col">
      <b>{{ t('Rôles') }}</b>
      <span><b>{{ t('Administrateur') }}</b> — {{ t('tout : stockage, VM, Docker, réseau, utilisateurs.') }}</span>
      <span><b>{{ t('Utilisateur') }}</b> — {{ t('fichiers, partages, moniteur, ouvrir les applications.') }}</span>
      <span><b>{{ t('Lecture seule') }}</b> — {{ t('consulter et télécharger des fichiers, sans rien modifier.') }}</span>
    </div>
    <Modal v-if="dlg" :title="t('Nouvel utilisateur')" @close="dlg = null">
      <div class="form">
        <div class="field"><label>{{ t("Nom d'utilisateur") }}</label><input class="input" :value="dlg.username" @input="dlg.username = $event.target.value.toLowerCase().replace(/\s/g, '')" autocapitalize="none" spellcheck="false" /></div>
        <div class="field"><label>{{ t('Mot de passe') }}</label><input class="input" type="password" v-model="dlg.password" autocomplete="new-password" /></div>
        <div class="field"><label>{{ t('Rôle') }}</label><select class="select" v-model="dlg.role"><option value="user">{{ t('Utilisateur') }}</option><option value="admin">{{ t('Administrateur') }}</option><option value="readonly">{{ t('Lecture seule') }}</option></select></div>
      </div>
      <template #footer><button class="btn" @click="dlg = null">{{ t('Annuler') }}</button><button class="btn primary" @click="create">{{ t('Créer') }}</button></template>
    </Modal>
  </div>
</template>

<script setup>
import { onMounted, ref } from 'vue'
import { UserPlus, Info, KeyRound, Trash2 } from 'lucide-vue-next'
import { api, date } from '../api'
import { store, toast, toastError } from '../store'
import { t } from '../i18n'
import Modal from '../components/Modal.vue'

const users = ref([])
const dlg = ref(null)
async function load() { try { users.value = await api.get('/users') } catch (e) { toastError(e) } }
async function create() { try { await api.post('/users', dlg.value); toast(t('Utilisateur créé'), 'success'); dlg.value = null; load() } catch (e) { toastError(e) } }
async function setRole(u, role) { try { await api.put('/users/' + u.id, { role }); load() } catch (e) { toastError(e); load() } }
async function resetPw(u) {
  const p = prompt(t('Nouveau mot de passe pour {u} (8 caractères min.)', { u: u.username }))
  if (!p) return
  try { await api.put('/users/' + u.id, { password: p }); toast(t('Mot de passe changé'), 'success') } catch (e) { toastError(e) }
}
async function reset2fa(u) { if (confirm(t('Désactiver la double authentification de {u} ?', { u: u.username }))) try { await api.put('/users/' + u.id, { reset_2fa: true }); load() } catch (e) { toastError(e) } }
async function remove(u) { if (confirm(t('Supprimer {u} ?', { u: u.username }))) try { await api.del('/users/' + u.id); load() } catch (e) { toastError(e) } }
onMounted(load)
</script>

<style scoped>
.app-main { height: 100%; }
.avatar { width: 28px; height: 28px; border-radius: 50%; background: linear-gradient(135deg, var(--accent), var(--accent-2)); color: #fff; display: grid; place-items: center; font-weight: 700; font-size: 12px; }
.sm-sel { height: 30px; width: 170px; }
</style>

<template>
  <section class="app-main">
    <div class="toolbar"><h2>{{ t('Pare-feu') }}</h2><div class="grow"></div><button class="btn sm" @click="load"><RefreshCw :size="14" /></button></div>
    <div v-if="fw" class="card col">
      <div class="row between wrap">
        <div class="row">
          <div class="app-icon md" :style="{ background: fw.enabled ? 'linear-gradient(135deg,#2fd18b,#1fa36b)' : 'linear-gradient(135deg,#ff5d6c,#c9303f)' }"><component :is="fw.enabled ? ShieldCheck : ShieldOff" :size="22" /></div>
          <div class="col" style="gap: 2px">
            <b>{{ fw.enabled ? t('Protection active') : t('Pare-feu désactivé') }}</b>
            <span class="small muted">{{ fw.enabled ? t('Les apps Docker et les VM ne sont joignables qu’à travers nasbyoni, avec connexion (401 sinon).') : t('Attention : tous les ports des apps sont joignables sans connexion.') }}</span>
          </div>
        </div>
        <label class="switch"><input type="checkbox" :checked="fw.enabled" @change="(e) => setFw({ enabled: e.target.checked })" /><span></span></label>
      </div>
      <div class="row between wrap">
        <div class="col" style="gap: 2px"><b class="small">{{ t('Réseau local et Tailscale uniquement') }}</b><span class="tiny muted">{{ t('Refuse toute connexion venant d’Internet, même si un port est redirigé sur la box.') }}</span></div>
        <label class="switch"><input type="checkbox" :checked="fw.lan_only" @change="(e) => setFw({ lan_only: e.target.checked })" /><span></span></label>
      </div>
      <div v-if="fw.enabled && !fw.active" class="notice warn small"><AlertTriangle :size="16" />{{ t('Les règles ne sont pas chargées (mode développement ou nftables absent).') }}</div>
    </div>

    <div v-if="fw" class="card col">
      <h4>{{ t('Services du NAS ouverts automatiquement') }}</h4>
      <div class="tiny muted">{{ t('Chacun exige un mot de passe du NAS. Ils se ferment tout seuls quand le service est désactivé.') }}</div>
      <div class="table-wrap"><table class="table small">
        <thead><tr><th>{{ t('Port') }}</th><th>{{ t('Protocole') }}</th><th>{{ t('Service') }}</th></tr></thead>
        <tbody><tr v-for="c in fw.core" :key="c.port + c.proto"><td class="mono">{{ c.port }}</td><td>{{ c.proto.toUpperCase() }}</td><td>{{ t(c.label) }}</td></tr></tbody></table></div>
    </div>

    <div v-if="fw" class="card col">
      <h4>{{ t('Accès direct (exceptions)') }}</h4>
      <div class="notice warn small"><AlertTriangle :size="16" /><div>{{ t('Un port ouvert ici est joignable SANS passer par la connexion du NAS : seule la protection de l’application elle-même s’applique. À réserver aux protocoles qui ne sont pas des pages web (DNS, VPN, partage pair-à-pair, applications TV…).') }}</div></div>
      <div v-if="!fw.rules.length" class="small muted">{{ t('Aucune exception : tout passe par la passerelle protégée.') }}</div>
      <div v-else class="table-wrap"><table class="table small">
        <thead><tr><th>{{ t('Port') }}</th><th>{{ t('Protocole') }}</th><th>{{ t('Raison') }}</th><th></th></tr></thead>
        <tbody><tr v-for="(r, i) in fw.rules" :key="i"><td class="mono">{{ r.port }}</td><td>{{ r.proto.toUpperCase() }}</td>
          <td>{{ r.label || '—' }} <span v-if="r.app" class="badge info">{{ r.app }}</span></td>
          <td class="actions"><button class="btn sm danger icon" @click="del(i)"><Trash2 :size="14" /></button></td></tr></tbody></table></div>
      <div class="row wrap">
        <input class="input mono" style="width: 150px" v-model.trim="nr.port" placeholder="32400" />
        <select class="select" style="width: 100px" v-model="nr.proto"><option value="tcp">TCP</option><option value="udp">UDP</option></select>
        <input class="input" style="flex: 1; min-width: 200px" v-model="nr.label" :placeholder="t('raison (ex. Plex pour la télé)')" />
        <button class="btn primary sm" :disabled="!nr.port" @click="add"><Plus :size="14" />{{ t('Ouvrir') }}</button>
      </div>
    </div>

    <details v-if="fw" class="card">
      <summary class="small">{{ t('Dernières connexions bloquées') }}</summary>
      <pre class="log" style="margin-top: 10px; max-height: 260px">{{ fw.blocked_log || t('Rien de bloqué récemment.') }}</pre>
    </details>
    <details class="card" @toggle="(e) => e.target.open && loadPreview()">
      <summary class="small">{{ t('Règles nftables générées (expert)') }}</summary>
      <pre class="log" style="margin-top: 10px; max-height: 360px">{{ preview }}</pre>
    </details>
  </section>
</template>

<script setup>
import { onMounted, reactive, ref } from 'vue'
import { RefreshCw, ShieldCheck, ShieldOff, AlertTriangle, Trash2, Plus } from 'lucide-vue-next'
import { api } from '../api'
import { toast, toastError } from '../store'
import { t } from '../i18n'

const fw = ref(null)
const preview = ref('')
const nr = reactive({ port: '', proto: 'tcp', label: '' })
async function load() { try { fw.value = await api.get('/firewall') } catch (e) { toastError(e) } }
async function loadPreview() { try { preview.value = (await api.get('/firewall/preview')).ruleset } catch (e) { preview.value = e.message } }
async function setFw(v) {
  if (v.enabled === false && !confirm(t('Désactiver le pare-feu ? Les ports des applications deviendront joignables sans connexion au NAS.'))) return load()
  try { await api.put('/firewall', v); toast(t('Pare-feu mis à jour'), 'success'); load() } catch (e) { toastError(e); load() }
}
async function add() {
  if (!confirm(t('Ouvrir le port {p}/{pr} sans protection par la connexion du NAS ?', { p: nr.port, pr: nr.proto.toUpperCase() }))) return
  try { await api.post('/firewall/rules', nr); nr.port = ''; nr.label = ''; toast(t('Port ouvert'), 'success'); load() } catch (e) { toastError(e) }
}
async function del(i) { try { await api.del('/firewall/rules/' + i); toast(t('Port refermé'), 'success'); load() } catch (e) { toastError(e) } }
onMounted(load)
</script>

<style scoped>
summary { cursor: pointer; font-weight: 600; }
</style>

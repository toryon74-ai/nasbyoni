<template>
  <div class="col" style="gap: 14px">
    <div class="toolbar"><h2>{{ t('Notifications') }}</h2><div class="grow"></div>
      <button class="btn sm" :disabled="busy" @click="test"><Send :size="14" />{{ t('Envoyer un test') }}</button>
      <button class="btn sm primary" :disabled="busy" @click="save">{{ t('Enregistrer') }}</button></div>
    <template v-if="c">
      <div class="card col">
        <h4>{{ t('Quand prévenir') }}</h4>
        <label class="check"><input type="checkbox" v-model="c.events.disk_fail" />{{ t('Un disque lâche (volume RAID dégradé, disque absent)') }}</label>
        <label class="check"><input type="checkbox" v-model="c.events.smart" />{{ t('L’état SMART d’un disque se dégrade') }}</label>
        <label class="check"><input type="checkbox" v-model="c.events.temp" />{{ t('Un disque chauffe beaucoup trop') }}</label>
        <div v-if="c.events.temp" class="form cols-2 indent">
          <div class="field"><label>{{ t('Écart avec la moyenne des autres disques') }} : {{ c.events.temp_delta }} °C</label><input type="range" min="3" max="25" v-model.number="c.events.temp_delta" /></div>
          <div class="field"><label>{{ t('Température maximum (disques durs, +12 °C pour les NVMe)') }} : {{ c.events.temp_max }} °C</label><input type="range" min="40" max="75" v-model.number="c.events.temp_max" /></div>
        </div>
        <label class="check"><input type="checkbox" v-model="c.events.update" />{{ t('Une mise à jour de nasbyoni est disponible') }}</label>
        <label class="check"><input type="checkbox" v-model="c.events.backup" />{{ t('Une sauvegarde échoue') }}</label>
      </div>

      <div class="card col">
        <div class="row between"><h4><Mail :size="16" /> {{ t('E-mail') }}</h4><label class="switch"><input type="checkbox" v-model="c.email.enabled" /><span></span></label></div>
        <div v-if="c.email.enabled" class="form cols-2">
          <div class="field"><label>{{ t('Serveur SMTP') }}</label><input class="input mono" v-model.trim="c.email.host" placeholder="smtp.gmail.com" /></div>
          <div class="field"><label>{{ t('Sécurité et port') }}</label>
            <div class="row"><select class="select" v-model="c.email.security"><option value="starttls">STARTTLS</option><option value="tls">SSL/TLS</option><option value="none">{{ t('aucune') }}</option></select>
              <input class="input" type="number" style="width: 100px" v-model.number="c.email.port" :placeholder="c.email.security === 'tls' ? '465' : '587'" /></div></div>
          <div class="field"><label>{{ t('Identifiant') }}</label><input class="input" v-model.trim="c.email.username" autocomplete="off" /></div>
          <div class="field"><label>{{ t('Mot de passe') }}</label><input class="input" type="password" v-model="smtpPw" :placeholder="hasSmtp ? t('enregistré') : ''" autocomplete="new-password" /></div>
          <div class="field"><label>{{ t('Expéditeur') }}</label><input class="input" v-model.trim="c.email.from" :placeholder="c.email.username" /></div>
          <div class="field"><label>{{ t('Destinataire(s)') }}</label><input class="input" v-model.trim="c.email.to" placeholder="moi@exemple.fr" /></div>
          <div class="tiny faint span-2">{{ t('Gmail : utilisez un « mot de passe d’application » (compte Google › Sécurité).') }}</div>
        </div>
      </div>

      <div class="card col">
        <div class="row between"><h4><MessageSquare :size="16" /> Discord</h4><label class="switch"><input type="checkbox" v-model="c.discord.enabled" /><span></span></label></div>
        <div v-if="c.discord.enabled" class="field"><label>{{ t('Adresse du webhook') }}</label><input class="input mono" v-model.trim="c.discord.webhook" placeholder="https://discord.com/api/webhooks/…" />
          <span class="tiny faint">{{ t('Sur Discord : Paramètres du salon › Intégrations › Webhooks › Nouveau webhook › Copier l’URL.') }}</span></div>
      </div>

      <div class="card col">
        <div class="row between"><h4><Smartphone :size="16" /> {{ t('Notifications push sur le téléphone') }}</h4></div>
        <div class="tiny muted">{{ t('Deux possibilités : l’application nasbyoni (vérifie toutes les 15 minutes environ), ou ntfy pour une alerte instantanée.') }}</div>
        <b class="small">{{ t('Appli nasbyoni') }}</b>
        <div v-if="inApp" class="row"><button class="btn sm primary" @click="registerPhone"><BellRing :size="14" />{{ t('Activer sur ce téléphone') }}</button></div>
        <div v-else class="tiny faint">{{ t('Ouvrez cette page depuis l’appli Android nasbyoni pour activer les notifications sur le téléphone.') }}</div>
        <table v-if="devices.length" class="table small"><thead><tr><th>{{ t('Appareil') }}</th><th>{{ t('Compte') }}</th><th>{{ t('Vu') }}</th><th></th></tr></thead>
          <tbody><tr v-for="d in devices" :key="d.id"><td>{{ d.name }}</td><td>{{ d.user }}</td><td class="tiny">{{ d.last_seen ? date(d.last_seen) : '—' }}</td>
            <td class="actions"><button class="btn sm danger icon" :title="t('Révoquer')" @click="rmDevice(d)"><Trash2 :size="14" /></button></td></tr></tbody></table>
        <div class="row between" style="margin-top: 6px"><b class="small">ntfy</b><label class="switch"><input type="checkbox" v-model="c.ntfy.enabled" /><span></span></label></div>
        <div v-if="c.ntfy.enabled" class="form cols-2">
          <div class="field"><label>{{ t('Serveur') }}</label><input class="input mono" v-model.trim="c.ntfy.server" /></div>
          <div class="field"><label>{{ t('Sujet (secret, difficile à deviner)') }}</label>
            <div class="row"><input class="input mono" v-model.trim="c.ntfy.topic" /><button class="btn sm" @click="c.ntfy.topic = 'nasbyoni-' + Math.random().toString(36).slice(2, 12)">{{ t('Générer') }}</button></div></div>
          <div class="field span-2"><label>{{ t('Jeton d’accès (serveur privé, facultatif)') }}</label><input class="input mono" type="password" v-model="ntfyTok" :placeholder="hasNtfy ? t('enregistré') : ''" /></div>
          <div class="tiny faint span-2">{{ t('Installez l’appli ntfy (Android / iPhone), puis abonnez-vous au même sujet.') }}</div>
        </div>
      </div>

      <div class="card col">
        <h4>{{ t('Dernières notifications') }}</h4>
        <div v-if="!history.length" class="tiny faint">{{ t('Aucune pour l’instant.') }}</div>
        <div v-for="h in history.slice(0, 30)" :key="h.id" class="hrow" :class="h.level">
          <b>{{ h.title }}</b><span class="tiny faint">{{ date(h.at) }}</span><div class="tiny muted">{{ h.body }}</div>
        </div>
      </div>
    </template>
  </div>
</template>

<script setup>
import { onMounted, ref } from 'vue'
import { Send, Mail, MessageSquare, Smartphone, BellRing, Trash2 } from 'lucide-vue-next'
import { api, date } from '../../api'
import { toast, toastError } from '../../store'
import { t } from '../../i18n'

const c = ref(null)
const hasSmtp = ref(false)
const hasNtfy = ref(false)
const smtpPw = ref('')
const ntfyTok = ref('')
const devices = ref([])
const history = ref([])
const busy = ref(false)
const inApp = !!(window.NasbyoniApp && window.NasbyoniApp.registerPush)

async function load() {
  try {
    const r = await api.get('/notify/config')
    c.value = r.config; hasSmtp.value = r.has_smtp_password; hasNtfy.value = r.has_ntfy_token
    devices.value = await api.get('/notify/devices')
    history.value = await api.get('/notify/history')
  } catch (e) { toastError(e) }
}
async function save() {
  busy.value = true
  try { await api.put('/notify/config', { ...c.value, smtp_password: smtpPw.value || null, ntfy_token: ntfyTok.value || null }); smtpPw.value = ''; toast(t('Réglages enregistrés'), 'success'); load() } catch (e) { toastError(e) } finally { busy.value = false }
}
async function test() {
  busy.value = true
  try { await save(); const r = await api.post('/notify/test'); toast(r.message, 'success', 8000); load() } catch (e) { toastError(e) } finally { busy.value = false }
}
async function registerPhone() {
  try {
    const r = await api.post('/notify/devices', { name: window.NasbyoniApp.deviceName ? window.NasbyoniApp.deviceName() : 'Téléphone' })
    window.NasbyoniApp.registerPush(r.token, String(r.since))
    toast(t('Notifications activées sur ce téléphone'), 'success')
    load()
  } catch (e) { toastError(e) }
}
async function rmDevice(d) { if (confirm(t('Révoquer {n} ? Il ne recevra plus de notifications ni ne pourra envoyer de fichiers.', { n: d.name }))) try { await api.del('/notify/devices/' + d.id); load() } catch (e) { toastError(e) } }
onMounted(load)
</script>

<style scoped>
h4 { display: flex; align-items: center; gap: 6px; margin: 0; }
.indent { padding-left: 26px; }
input[type='range'] { width: 100%; accent-color: var(--accent); }
.hrow { padding: 8px 10px; border-left: 3px solid var(--border); background: var(--panel); border-radius: 8px; display: grid; grid-template-columns: 1fr auto; gap: 2px 10px; }
.hrow .muted { grid-column: 1 / -1; }
.hrow.critical { border-left-color: #ff4d6d; } .hrow.warning { border-left-color: #ffb547; } .hrow.ok { border-left-color: #2fd18b; } .hrow.info { border-left-color: var(--accent); }
.switch { position: relative; width: 40px; height: 22px; }
.switch input { opacity: 0; width: 0; height: 0; }
.switch span { position: absolute; inset: 0; border-radius: 22px; background: var(--border); transition: 0.2s; cursor: pointer; }
.switch span::before { content: ''; position: absolute; left: 3px; top: 3px; width: 16px; height: 16px; border-radius: 50%; background: #fff; transition: 0.2s; }
.switch input:checked + span { background: var(--accent); }
.switch input:checked + span::before { transform: translateX(18px); }
</style>

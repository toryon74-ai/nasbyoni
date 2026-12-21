<template>
  <div class="center">
    <div class="setup glass">
      <div class="brand">
        <img src="/favicon.svg" width="44" height="44" alt="" />
        <div>
          <h2>{{ t('Bienvenue sur nasbyoni') }}</h2>
          <div class="muted small">{{ t('Configurons votre NAS en quelques secondes') }}</div>
        </div>
      </div>
      <div class="steps">
        <div v-for="(s, i) in steps" :key="i" class="step" :class="{ active: step === i, done: step > i }">
          <span>{{ i + 1 }}</span>{{ t(s) }}
        </div>
      </div>

      <div v-if="step === 0" class="form">
        <div class="field">
          <label>{{ t('Langue') }}</label>
          <div class="langs">
            <button class="card hover lang" :class="{ sel: form.lang === 'fr' }" @click="pickLang('fr')">🇫🇷 Français</button>
            <button class="card hover lang" :class="{ sel: form.lang === 'en' }" @click="pickLang('en')">🇬🇧 English</button>
          </div>
        </div>
      </div>

      <div v-if="step === 1" class="form">
        <div class="notice info"><ShieldCheck :size="18" />{{ t('Ce compte administrateur gère tout le NAS. Il sert aussi pour les partages SMB/FTP.') }}</div>
        <div class="field"><label>{{ t("Nom d'utilisateur") }}</label><input class="input" :value="form.username" @input="form.username = $event.target.value.toLowerCase().replace(/\s/g, '')" autocapitalize="none" spellcheck="false" autocomplete="username" placeholder="admin" /></div>
        <div class="field"><label>{{ t('Mot de passe') }}</label><input class="input" type="password" v-model="form.password" autocomplete="new-password" /></div>
        <div class="field"><label>{{ t('Confirmer le mot de passe') }}</label><input class="input" type="password" v-model="form.password2" autocomplete="new-password" /></div>
      </div>

      <div v-if="step === 2" class="form">
        <div class="field"><label>{{ t('Nom du NAS sur le réseau') }}</label><input class="input" v-model.trim="form.hostname" />
          <span class="hint">{{ t('Accessible ensuite via http://{h}.local', { h: form.hostname || 'nasbyoni' }) }}</span></div>
        <div class="field"><label>{{ t('Fuseau horaire') }}</label>
          <input class="input" v-model="form.timezone" list="tzlist" />
          <datalist id="tzlist"><option v-for="z in tzs" :key="z" :value="z" /></datalist>
        </div>
      </div>

      <div v-if="error" class="notice danger">{{ error }}</div>

      <div class="row between">
        <button class="btn ghost" :disabled="step === 0 || busy" @click="step--">{{ t('Retour') }}</button>
        <button class="btn primary" :disabled="busy" @click="next">
          <span v-if="busy" class="spinner"></span>
          {{ step < 2 ? t('Continuer') : t('Terminer') }}
        </button>
      </div>
    </div>
  </div>
</template>

<script setup>
import { reactive, ref } from 'vue'
import { ShieldCheck } from 'lucide-vue-next'
import { api, setToken } from '../api'
import { loadSession, store } from '../store'
import { t, setLang, lang } from '../i18n'

const steps = ['Langue', 'Administrateur', 'Mon NAS']
const step = ref(0)
const busy = ref(false)
const error = ref('')
const tzs = ['Europe/Paris', 'Europe/Brussels', 'Europe/Zurich', 'Europe/London', 'America/Montreal', 'Africa/Casablanca', 'Africa/Algiers', 'Africa/Tunis', 'Africa/Dakar', 'Indian/Reunion', 'America/Martinique', 'UTC']
const form = reactive({
  lang: lang.value,
  username: '',
  password: '',
  password2: '',
  hostname: store.hostname || 'nasbyoni',
  timezone: Intl.DateTimeFormat().resolvedOptions().timeZone || 'Europe/Paris',
})
function pickLang(l) { form.lang = l; setLang(l) }

async function next() {
  error.value = ''
  if (step.value === 1) {
    if (!/^[a-z][a-z0-9_-]{0,31}$/.test(form.username)) return (error.value = t("Nom d'utilisateur : lettres sans accent, chiffres, - et _, commence par une lettre (les majuscules sont mises en minuscules)"))
    if (form.password.length < 8) return (error.value = t('Le mot de passe doit faire au moins 8 caractères'))
    if (form.password !== form.password2) return (error.value = t('Les mots de passe ne correspondent pas'))
  }
  if (step.value < 2) return step.value++
  busy.value = true
  try {
    const r = await api.post('/setup', form)
    setToken(r.token)
    await loadSession()
  } catch (e) {
    error.value = e.message
  } finally {
    busy.value = false
  }
}
</script>

<style scoped>
.center { height: 100%; display: grid; place-items: center; padding: 20px; overflow: auto; }
.setup { width: min(520px, 100%); border-radius: 24px; padding: 28px; display: flex; flex-direction: column; gap: 20px; }
.brand { display: flex; gap: 14px; align-items: center; }
.steps { display: flex; gap: 8px; }
.step { flex: 1; display: flex; align-items: center; gap: 8px; font-size: 12.5px; color: var(--faint); padding-bottom: 8px; border-bottom: 2px solid var(--border); }
.step span { width: 20px; height: 20px; border-radius: 50%; display: grid; place-items: center; background: var(--panel-2); font-size: 11px; font-weight: 700; }
.step.active { color: var(--text); border-color: var(--accent); }
.step.active span, .step.done span { background: var(--accent); color: #fff; }
.langs { display: grid; grid-template-columns: 1fr 1fr; gap: 10px; }
.lang { font: inherit; color: var(--text); font-size: 15px; padding: 18px; text-align: center; }
.lang.sel { border-color: var(--accent); background: color-mix(in srgb, var(--accent) 16%, transparent); }
</style>

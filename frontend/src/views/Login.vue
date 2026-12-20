<template>
  <div class="center">
    <div class="clock">
      <div class="time">{{ time }}</div>
      <div class="date">{{ dateStr }}</div>
    </div>
    <form class="login glass" @submit.prevent="submit">
      <div class="brand">
        <img src="/favicon.svg" width="40" height="40" alt="" />
        <div>
          <h3>{{ store.hostname }}</h3>
          <div class="muted small">nasbyoni</div>
        </div>
      </div>
      <template v-if="!need2fa">
        <input class="input big" v-model.trim="username" :placeholder="t('Utilisateur')" autocomplete="username" autofocus />
        <input class="input big" type="password" v-model="password" :placeholder="t('Mot de passe')" autocomplete="current-password" />
      </template>
      <template v-else>
        <div class="muted small">{{ t("Entrez le code à 6 chiffres de votre application d'authentification") }}</div>
        <input class="input big code" v-model.trim="code" inputmode="numeric" maxlength="6" placeholder="000000" autofocus />
      </template>
      <div v-if="error" class="notice danger small">{{ error }}</div>
      <button class="btn primary big" :disabled="busy">
        <span v-if="busy" class="spinner"></span>{{ t('Se connecter') }}
      </button>
      <div class="row between tiny faint">
        <button type="button" class="btn ghost sm" @click="toggleLang">{{ lang === 'fr' ? 'English' : 'Français' }}</button>
        <span>v{{ version }}</span>
      </div>
    </form>
  </div>
</template>

<script setup>
import { onMounted, onUnmounted, ref } from 'vue'
import { api, setToken } from '../api'
import { loadSession, store } from '../store'
import { t, lang, setLang } from '../i18n'

const username = ref('')
const password = ref('')
const code = ref('')
const need2fa = ref(false)
const busy = ref(false)
const error = ref('')
const version = ref('')
const time = ref('')
const dateStr = ref('')
let timer
function tick() {
  const d = new Date()
  time.value = d.toLocaleTimeString(lang.value, { hour: '2-digit', minute: '2-digit' })
  dateStr.value = d.toLocaleDateString(lang.value, { weekday: 'long', day: 'numeric', month: 'long' })
}
onMounted(async () => {
  tick(); timer = setInterval(tick, 5000)
  try { version.value = (await api.get('/setup/status')).version } catch { /* */ }
})
onUnmounted(() => clearInterval(timer))
const toggleLang = () => setLang(lang.value === 'fr' ? 'en' : 'fr')

async function submit() {
  error.value = ''
  busy.value = true
  try {
    const r = await api.post('/auth/login', { username: username.value, password: password.value, code: code.value })
    if (r.need_2fa) { need2fa.value = true; return }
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
.center { height: 100%; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 34px; padding: 20px; }
.clock { text-align: center; text-shadow: 0 4px 30px rgba(0,0,0,.35); }
.time { font-size: clamp(56px, 10vw, 96px); font-weight: 250; letter-spacing: -0.04em; line-height: 1; }
.date { font-size: 18px; color: var(--muted); margin-top: 8px; text-transform: capitalize; }
.login { width: min(360px, 100%); border-radius: 22px; padding: 24px; display: flex; flex-direction: column; gap: 12px; }
.brand { display: flex; gap: 12px; align-items: center; margin-bottom: 6px; }
.big { height: 42px; font-size: 15px; }
.code { text-align: center; letter-spacing: 0.5em; font-size: 22px; font-family: var(--mono); }
</style>

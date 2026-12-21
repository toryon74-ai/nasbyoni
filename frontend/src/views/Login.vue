<template>
  <div class="center">
    <div class="clock">
      <div class="time">{{ time }}</div>
      <div class="date">{{ dateStr }}</div>
    </div>
    <form class="login glass" @submit.prevent="submit">
      <div class="avatar" :style="{ background: avatarBg }">{{ (username || store.hostname || 'N')[0].toUpperCase() }}</div>
      <div class="hello">
        <h3>{{ remembered ? t('Bon retour, {u}', { u: username }) : t('Bienvenue sur {h}', { h: store.hostname }) }}</h3>
        <div class="muted small">{{ remembered ? store.hostname : t('Connectez-vous à votre NAS') }}</div>
      </div>
      <template v-if="!need2fa">
        <input v-show="!remembered" class="input big" v-model.trim="username" :placeholder="t('Utilisateur')" autocomplete="username" :autofocus="!remembered" />
        <div class="pw">
          <input ref="pwEl" class="input big" type="password" v-model="password" :placeholder="t('Mot de passe')" autocomplete="current-password" :autofocus="remembered" />
          <button class="btn primary go" :disabled="busy || !password" :title="t('Se connecter')"><span v-if="busy" class="spinner"></span><ArrowRight v-else :size="18" /></button>
        </div>
        <button v-if="remembered" type="button" class="btn ghost sm other" @click="remembered = false; username = ''">{{ t('Changer de compte') }}</button>
      </template>
      <template v-else>
        <div class="muted small">{{ t("Entrez le code à 6 chiffres de votre application d'authentification") }}</div>
        <input class="input big code" v-model.trim="code" inputmode="numeric" maxlength="6" placeholder="000000" autofocus />
        <button class="btn primary big" :disabled="busy"><span v-if="busy" class="spinner"></span>{{ t('Valider') }}</button>
      </template>
      <div v-if="error" class="notice danger small">{{ error }}</div>
      <div class="row between tiny faint foot">
        <button type="button" class="btn ghost sm" @click="toggleLang">{{ lang === 'fr' ? 'English' : 'Français' }}</button>
        <span>nasbyoni {{ version }}</span>
      </div>
    </form>
  </div>
</template>

<script setup>
import { computed, onMounted, onUnmounted, ref } from 'vue'
import { ArrowRight } from 'lucide-vue-next'
import { api, setToken } from '../api'
import { loadSession, store } from '../store'
import { t, lang, setLang } from '../i18n'

let last = ''
try { last = localStorage.getItem('nb_last_user') || '' } catch { /* */ }
const username = ref(last)
const remembered = ref(!!last)
const pwEl = ref(null)
const avatarBg = computed(() => {
  const n = [...(username.value || 'nas')].reduce((h, c) => (h * 31 + c.charCodeAt(0)) % 360, 11)
  return `linear-gradient(135deg, hsl(${n} 75% 58%), hsl(${(n + 60) % 360} 75% 48%))`
})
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
    try { localStorage.setItem('nb_last_user', username.value.toLowerCase()) } catch { /* */ }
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
.login { width: min(360px, 100%); border-radius: 26px; padding: 30px 26px 18px; display: flex; flex-direction: column; align-items: stretch; gap: 12px; }
.avatar { width: 84px; height: 84px; border-radius: 50%; align-self: center; display: grid; place-items: center; font-size: 36px; font-weight: 600; color: #fff; box-shadow: 0 10px 30px rgba(0,0,0,.35), inset 0 0 0 3px rgba(255,255,255,.18); margin-top: -2px; }
.hello { text-align: center; margin-bottom: 4px; }
.hello h3 { margin: 0 0 2px; font-size: 18px; }
.pw { position: relative; }
.pw .input { padding-right: 52px; width: 100%; }
.pw .go { position: absolute; right: 4px; top: 4px; height: 34px; width: 40px; padding: 0; border-radius: 10px; display: grid; place-items: center; }
.other { align-self: center; }
.foot { margin-top: 6px; }
.big { height: 42px; font-size: 15px; }
.code { text-align: center; letter-spacing: 0.5em; font-size: 22px; font-family: var(--mono); }
</style>

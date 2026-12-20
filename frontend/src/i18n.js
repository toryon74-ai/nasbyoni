// Traduction : le texte français sert de clé, l'anglais est dans en.js.
import { ref } from 'vue'
import en from './en.js'

export const lang = ref((() => {
  try { return localStorage.getItem('nb_lang') || (navigator.language || 'fr').slice(0, 2) } catch { return 'fr' }
})() === 'en' ? 'en' : 'fr')

export function setLang(l) {
  lang.value = l === 'en' ? 'en' : 'fr'
  try { localStorage.setItem('nb_lang', lang.value) } catch { /* */ }
  document.documentElement.lang = lang.value
}

/** t('Bonjour {name}', { name }) */
export function t(fr, vars) {
  let s = lang.value === 'en' ? (en[fr] || fr) : fr
  if (vars) for (const k in vars) s = s.replaceAll(`{${k}}`, vars[k])
  return s
}

export default {
  install(app) {
    app.config.globalProperties.t = t
  },
}

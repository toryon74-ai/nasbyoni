import { reactive } from 'vue'
import { api, setToken } from './api'

export const store = reactive({
  ready: false,
  needsSetup: false,
  hostname: 'nasbyoni',
  user: null,
  settings: { wallpaper: 'aurora', theme: 'dark', accent: '#7c5cff' },
  /** bureau personnel (par compte) */
  desk: { widgets: { clock: true, system: true, storage: true, network: true }, iconSize: 'm', labels: true, order: [], hidden: [], widgetsSide: 'left' },
  windows: [],
  zTop: 10,
  toasts: [],
  jobs: [],
  info: null,
  update: null,
})

let toastId = 0
export function toast(message, type = 'info', timeout = 4500) {
  const id = ++toastId
  store.toasts.push({ id, message, type })
  setTimeout(() => {
    const i = store.toasts.findIndex((t) => t.id === id)
    if (i >= 0) store.toasts.splice(i, 1)
  }, timeout)
}
export function toastError(e) { toast(e?.message || String(e), 'error', 7000) }

// ---------- fenêtres
let winId = 0
export function openApp(app, props = {}) {
  const key = app.id + (props.key ? ':' + props.key : '')
  const existing = store.windows.find((w) => w.key === key)
  if (existing) {
    existing.minimized = false
    focus(existing)
    if (props) Object.assign(existing.props, props)
    return existing
  }
  const n = store.windows.length
  const vw = window.innerWidth, vh = window.innerHeight
  const w = Math.min(app.width || 1040, vw - 40)
  const h = Math.min(app.height || 680, vh - 90)
  const mobile = vw < 760
  const win = reactive({
    id: ++winId,
    key,
    app,
    props,
    title: props.title || app.name,
    x: mobile ? 0 : Math.max(10, (vw - w) / 2 + n * 24 - 60),
    y: mobile ? 0 : Math.max(56, (vh - h) / 2 + n * 20 - 20),
    w: mobile ? vw : w,
    h: mobile ? vh : h,
    z: ++store.zTop,
    maximized: mobile,
    minimized: false,
  })
  store.windows.push(win)
  return win
}
export function closeWindow(win) {
  const i = store.windows.indexOf(win)
  if (i >= 0) store.windows.splice(i, 1)
}
export function focus(win) { win.z = ++store.zTop }

// bouton « retour » de l'application Android : ferme d'abord l'aperçu / la fenêtre du dessus
window.__nbBack = () => {
  const esc = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true })
  if (document.querySelector('.pv, .overlay')) { (document.querySelector('.pv') || document.activeElement || document).dispatchEvent(esc); const o = document.querySelector('.overlay'); if (o) o.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true })); return true }
  const open = store.windows.filter((w) => !w.minimized)
  if (!open.length) return false
  closeWindow(open.reduce((a, b) => (a.z > b.z ? a : b)))
  return true
}

// ---------- bureau personnel
const deskDefaults = () => ({ widgets: { clock: true, system: true, storage: true, network: true }, iconSize: 'm', labels: true, order: [], hidden: [], widgetsSide: 'left' })
export async function loadDesk() {
  try {
    const d = await api.get('/auth/desktop')
    store.desk = { ...deskDefaults(), ...d, widgets: { ...deskDefaults().widgets, ...(d.widgets || {}) } }
    for (const k of ['wallpaper', 'theme', 'accent']) if (d[k]) store.settings[k] = d[k]
  } catch {}
}
let deskTimer
/** Enregistre le bureau de ce compte (regroupé pour ne pas envoyer à chaque clic). */
export function saveDesk(patch = {}) {
  Object.assign(store.desk, patch)
  for (const k of ['wallpaper', 'theme', 'accent']) if (k in patch) store.settings[k] = patch[k] || store.globalSettings?.[k] || store.settings[k]
  clearTimeout(deskTimer)
  deskTimer = setTimeout(() => api.put('/auth/desktop', JSON.parse(JSON.stringify(store.desk))).catch(() => {}), 400)
}

// ---------- session
export async function loadSession() {
  const s = await api.get('/setup/status')
  store.needsSetup = s.needs_setup
  store.wizardDone = s.wizard_done
  store.hostname = s.hostname
  window.__nbGatewayPort = s.gateway_port || 8090
  if (!s.needs_setup) {
    try {
      store.user = await api.get('/auth/me')
      // cookie HttpOnly pour la passerelle des applications
      api.post('/auth/cookie').catch(() => {})
      const settings = await api.get('/system/settings')
      Object.assign(store.settings, settings)
      store.globalSettings = { ...settings }
      await loadDesk()
    } catch {
      store.user = null
    }
  }
  store.ready = true
}

export function logout() {
  api.post('/auth/logout').catch(() => {})
  setToken('')
  store.user = null
  store.windows.splice(0)
}

// ---------- tâches (centre de notifications)
let jobsTimer = null
let jobsInit = false
const seenDone = new Set()
export function pollJobsSoon() { setTimeout(() => jobsTick && jobsTick(), 300) }
let jobsTick = null
export function startJobsPolling() {
  if (jobsTimer) return
  const tick = async () => {
    if (!store.user) return
    try {
      const jobs = await api.get('/jobs')
      for (const j of jobs) {
        if (j.status !== 'running' && !seenDone.has(j.id)) {
          seenDone.add(j.id)
          // ne notifier que les tâches terminées depuis l'ouverture de la page
          if (jobsInit) {
            toast(`${j.title} : ${j.message || (j.status === 'done' ? 'terminé' : 'erreur')}`, j.status === 'done' ? 'success' : 'error', 8000)
            window.dispatchEvent(new CustomEvent('nb-job-done', { detail: j }))
          }
        }
      }
      store.jobs = jobs
      jobsInit = true
    } catch { /* hors ligne */ }
  }
  jobsTick = tick
  tick()
  jobsTimer = setInterval(tick, 2000)
}

/** Attend la fin d'une tâche */
export function waitJob(id) {
  return new Promise((resolve, reject) => {
    const h = (e) => {
      if (e.detail.id !== id) return
      window.removeEventListener('nb-job-done', h)
      e.detail.status === 'done' ? resolve(e.detail) : reject(new Error(e.detail.message))
    }
    window.addEventListener('nb-job-done', h)
  })
}

/** Ouvre une application Docker dans une fenêtre du NAS */
export async function openContainerApp(id, title, icon, path = '/') {
  const { innerApps } = await import('./apps')
  openApp(innerApps.appView, { key: id, id, title: title || id, icon, path })
}

// Petit client pour l'API du NAS
import { lang } from './i18n'
const TOKEN_KEY = 'nb_token'

export function getToken() {
  try { return localStorage.getItem(TOKEN_KEY) || '' } catch { return '' }
}
export function setToken(t) {
  try {
    if (t) localStorage.setItem(TOKEN_KEY, t)
    else localStorage.removeItem(TOKEN_KEY)
  } catch { /* stockage indisponible */ }
}

export class ApiError extends Error {
  constructor(msg, status) { super(msg); this.status = status }
}

async function req(method, url, body) {
  const headers = {}
  const t = getToken()
  if (t) headers.Authorization = `Bearer ${t}`
  let payload
  if (body !== undefined) {
    headers['Content-Type'] = 'application/json'
    payload = JSON.stringify(body)
  }
  const r = await fetch('/api' + url, { method, headers, body: payload })
  let data = null
  const text = await r.text()
  try { data = text ? JSON.parse(text) : null } catch { data = text }
  if (!r.ok) {
    if (r.status === 401) window.dispatchEvent(new CustomEvent('nb-unauthorized'))
    throw new ApiError((data && data.error) || `Erreur ${r.status}`, r.status)
  }
  return data
}

export const api = {
  get: (u) => req('GET', u),
  post: (u, b = {}) => req('POST', u, b),
  put: (u, b = {}) => req('PUT', u, b),
  del: (u, b) => req('DELETE', u, b),
}

/** Envoi de fichier avec progression */
export function upload(url, files, onProgress) {
  return new Promise((resolve, reject) => {
    const fd = new FormData()
    for (const f of files) fd.append('file', f, f.name)
    const x = new XMLHttpRequest()
    x.open('POST', '/api' + url)
    x.setRequestHeader('Authorization', `Bearer ${getToken()}`)
    x.upload.onprogress = (e) => e.lengthComputable && onProgress && onProgress((e.loaded / e.total) * 100)
    x.onload = () => {
      let d = null
      try { d = JSON.parse(x.responseText) } catch { /* */ }
      if (x.status >= 200 && x.status < 300) resolve(d)
      else reject(new ApiError((d && d.error) || `Erreur ${x.status}`, x.status))
    }
    x.onerror = () => reject(new ApiError('connexion perdue', 0))
    x.send(fd)
  })
}

export function wsUrl(path) {
  const proto = location.protocol === 'https:' ? 'wss' : 'ws'
  const sep = path.includes('?') ? '&' : '?'
  return `${proto}://${location.host}/api${path}${sep}token=${encodeURIComponent(getToken())}`
}

export function downloadUrl(path, inline = false) {
  return `/api/files/download?path=${encodeURIComponent(path)}${inline ? '&inline=true' : ''}&token=${encodeURIComponent(getToken())}`
}

export function thumbUrl(path) {
  return `/api/files/thumb?path=${encodeURIComponent(path)}&token=${encodeURIComponent(getToken())}`
}

// ---------- formatage
export function bytes(n, dec = 1) {
  if (n === null || n === undefined || isNaN(n)) return '—'
  const u = lang.value === 'en' ? ['B', 'KB', 'MB', 'GB', 'TB', 'PB'] : ['o', 'Ko', 'Mo', 'Go', 'To', 'Po']
  let i = 0
  let v = Number(n)
  while (v >= 1024 && i < u.length - 1) { v /= 1024; i++ }
  return `${v.toFixed(i === 0 ? 0 : dec)} ${u[i]}`
}
export function rate(n) { return bytes(n) + '/s' }
export function pct(a, b) { return b ? Math.round((a / b) * 100) : 0 }
export function duration(s) {
  s = Math.floor(s || 0)
  const d = Math.floor(s / 86400), h = Math.floor((s % 86400) / 3600), m = Math.floor((s % 3600) / 60)
  return d ? `${d} ${lang.value === 'en' ? 'd' : 'j'} ${h} h` : h ? `${h} h ${m} min` : `${m} min`
}
export function date(ts) {
  if (!ts) return '—'
  return new Date(ts * 1000).toLocaleString(lang.value)
}

/** Adresse d'une application Docker via la passerelle du NAS (aucun port à ouvrir sur la box) */
export function appUrl(id, path = '/') {
  const port = window.__nbGatewayPort || 8090
  return `${location.protocol}//${location.hostname}:${port}/app/${encodeURIComponent(id)}${path.startsWith('/') ? path : '/' + path}`
}

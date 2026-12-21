import { defineAsyncComponent, markRaw } from 'vue'
import {
  FolderOpen, Store, Container, MonitorPlay, Disc3, HardDrive, Share2, Network, Users,
  Settings, Activity, SquareTerminal, ArchiveRestore, Cloud, Globe, AppWindow, Server,
} from 'lucide-vue-next'

const c = (loader) => markRaw(defineAsyncComponent(loader))

// Applications système (toujours présentes sur le bureau)
export const systemApps = [
  { id: 'files', name: 'Fichiers', icon: markRaw(FolderOpen), color: 'linear-gradient(135deg,#ffb347,#ff8a3d)', component: c(() => import('./apps/Files.vue')), width: 1080, height: 680 },
  { id: 'store', name: 'Boutique', icon: markRaw(Store), color: 'linear-gradient(135deg,#7c5cff,#b05cff)', component: c(() => import('./apps/AppStore.vue')), width: 1160, height: 760 },
  { id: 'docker', name: 'Docker', icon: markRaw(Container), color: 'linear-gradient(135deg,#2496ed,#3ec6ff)', component: c(() => import('./apps/Docker.vue')), width: 1120, height: 720, admin: true },
  { id: 'vms', name: 'Machines virtuelles', icon: markRaw(MonitorPlay), color: 'linear-gradient(135deg,#00c9a7,#00a3ff)', component: c(() => import('./apps/VMs.vue')), width: 1180, height: 780, admin: true },
  { id: 'isos', name: 'ISO', icon: markRaw(Disc3), color: 'linear-gradient(135deg,#ff5d8f,#ff9a5d)', component: c(() => import('./apps/Isos.vue')), width: 880, height: 600, admin: true },
  { id: 'storage', name: 'Stockage', icon: markRaw(HardDrive), color: 'linear-gradient(135deg,#5b7cfa,#4ad3ff)', component: c(() => import('./apps/Storage.vue')), width: 1160, height: 780, admin: true },
  { id: 'cloud', name: 'Cloud', icon: markRaw(Cloud), color: 'linear-gradient(135deg,#3ec6ff,#8fe3ff)', component: c(() => import('./apps/Cloud.vue')), width: 920, height: 640, admin: true },
  { id: 'shares', name: 'Partages', icon: markRaw(Share2), color: 'linear-gradient(135deg,#1fd1a0,#5bd96b)', component: c(() => import('./apps/Shares.vue')), width: 1040, height: 700, admin: true },
  { id: 'backups', name: 'Sauvegardes', icon: markRaw(ArchiveRestore), color: 'linear-gradient(135deg,#f7b733,#fc4a1a)', component: c(() => import('./apps/Backups.vue')), width: 960, height: 640, admin: true },
  { id: 'network', name: 'Réseau', icon: markRaw(Network), color: 'linear-gradient(135deg,#4facfe,#6a5cff)', component: c(() => import('./apps/Network.vue')), width: 980, height: 660, admin: true },
  { id: 'cluster', name: 'Mes NAS', icon: markRaw(Server), color: 'linear-gradient(135deg,#6a5cff,#00c9a7)', component: c(() => import('./apps/Cluster.vue')), width: 1180, height: 780, admin: true },
  { id: 'browser', name: 'Navigateur', icon: markRaw(Globe), color: 'linear-gradient(135deg,#00c6ff,#0072ff)', component: c(() => import('./apps/Browser.vue')), width: 1200, height: 780 },
  { id: 'monitor', name: 'Moniteur', icon: markRaw(Activity), color: 'linear-gradient(135deg,#ff4d6d,#ff8fa3)', component: c(() => import('./apps/Monitor.vue')), width: 1180, height: 760 },
  { id: 'terminal', name: 'Terminal', icon: markRaw(SquareTerminal), color: 'linear-gradient(135deg,#2b3245,#4b5675)', component: c(() => import('./apps/Terminal.vue')), width: 900, height: 560, admin: true },
  { id: 'users', name: 'Utilisateurs', icon: markRaw(Users), color: 'linear-gradient(135deg,#a18cd1,#fbc2eb)', component: c(() => import('./apps/Users.vue')), width: 860, height: 600, admin: true },
  { id: 'settings', name: 'Paramètres', icon: markRaw(Settings), color: 'linear-gradient(135deg,#8e9eab,#5f6c7b)', component: c(() => import('./apps/Settings.vue')), width: 980, height: 700 },
]

export const appById = (id) => systemApps.find((a) => a.id === id)

// Fenêtres internes (ouvertes depuis d'autres apps)
export const innerApps = {
  vmConsole: { id: 'vmconsole', name: 'Console', icon: markRaw(MonitorPlay), color: 'linear-gradient(135deg,#00c9a7,#00a3ff)', component: c(() => import('./apps/VmConsole.vue')), width: 1060, height: 720 },
  vmEditor: { id: 'vmeditor', name: 'VM', icon: markRaw(MonitorPlay), color: 'linear-gradient(135deg,#00c9a7,#00a3ff)', component: c(() => import('./apps/VmEditor.vue')), width: 1000, height: 760 },
  appView: { id: 'appview', name: 'Application', icon: markRaw(AppWindow), color: 'linear-gradient(135deg,#7c5cff,#00c2ff)', component: c(() => import('./apps/AppView.vue')), width: 1200, height: 780 },
  appBackups: { id: 'appbackups', name: 'Sauvegardes', icon: markRaw(Container), color: 'linear-gradient(135deg,#22c1ee,#7c5cff)', component: c(() => import('./apps/AppBackups.vue')), width: 720, height: 680 },
  appSettings: { id: 'appsettings', name: 'Réglages', icon: markRaw(Container), color: 'linear-gradient(135deg,#2496ed,#1d63ed)', component: c(() => import('./apps/AppSettings.vue')), width: 860, height: 760 },
  containerConsole: { id: 'cconsole', name: 'Console', icon: markRaw(SquareTerminal), color: 'linear-gradient(135deg,#2496ed,#1d63ed)', component: c(() => import('./apps/ContainerConsole.vue')), width: 900, height: 560 },
  editor: { id: 'editor', name: 'Éditeur', icon: markRaw(FolderOpen), color: 'linear-gradient(135deg,#ffb347,#ff8a3d)', component: c(() => import('./apps/TextEditor.vue')), width: 880, height: 620 },
}

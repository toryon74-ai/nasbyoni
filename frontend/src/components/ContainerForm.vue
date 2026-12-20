<template>
  <div class="cf col">
    <section>
      <h4><Box :size="15" />{{ t('Image et nom') }}</h4>
      <div class="form cols-2">
        <div class="field"><label>{{ t('Image Docker') }}</label><input class="input mono" v-model.trim="s.image" placeholder="lscr.io/linuxserver/jellyfin:latest" />
          <span class="tiny faint">{{ t('Changez le tag (après « : ») pour passer à une autre version.') }}</span></div>
        <div class="field"><label>{{ t('Nom du conteneur') }}</label><input class="input mono" v-model.trim="s.name" :placeholder="t('automatique')" /></div>
      </div>
    </section>

    <section>
      <h4><Network :size="15" />{{ t('Réseau et ports') }}</h4>
      <div class="form cols-2">
        <div class="field"><label>{{ t('Réseau') }}</label>
          <select class="select" v-model="s.network">
            <option value="">bridge ({{ t('défaut') }})</option><option value="host">host ({{ t('réseau du NAS') }})</option><option value="none">none ({{ t('aucun') }})</option>
            <option v-for="n in (networks || []).filter((x) => !['bridge', 'host', 'none'].includes(x.Name))" :key="n.ID" :value="n.Name">{{ n.Name }} ({{ n.Driver }})</option>
            <option v-if="s.network && !isKnownNet" :value="s.network">{{ s.network }}</option>
          </select></div>
        <div class="field"><label>{{ t('Nom d’hôte') }}</label><input class="input mono" v-model.trim="s.hostname" :placeholder="t('automatique')" /></div>
      </div>
      <div v-if="s.network === 'host'" class="tiny muted">{{ t('En mode host, le conteneur utilise directement les ports du NAS : les correspondances ci-dessous sont ignorées.') }}</div>
      <div class="rows">
        <div class="rhead"><span>{{ t('Port du NAS') }}</span><span></span><span>{{ t('Port du conteneur') }}</span><span>{{ t('Protocole') }}</span><span></span></div>
        <div v-for="(p, i) in s.ports" :key="'p' + i" class="r ports">
          <input class="input mono" v-model.trim="p.host" placeholder="8080" /><ArrowRight :size="14" /><input class="input mono" v-model.trim="p.container" placeholder="80" />
          <select class="select" v-model="p.protocol"><option value="tcp">TCP</option><option value="udp">UDP</option></select>
          <button class="btn sm icon" @click="s.ports.splice(i, 1)"><X :size="13" /></button>
        </div>
        <button class="btn sm add" @click="s.ports.push({ host: '', container: '', protocol: 'tcp', ip: '' })"><Plus :size="13" />{{ t('Ajouter un port') }}</button>
      </div>
    </section>

    <section>
      <h4><FolderTree :size="15" />{{ t('Dossiers (volumes)') }}</h4>
      <div class="tiny muted">{{ t('À gauche un dossier du NAS (ex. /DATA/Media) ou le nom d’un volume Docker, à droite son emplacement dans le conteneur.') }}</div>
      <div class="rows">
        <div v-for="(v, i) in s.volumes" :key="'v' + i" class="r vols">
          <input class="input mono" v-model.trim="v.host" list="cf-folders" placeholder="/DATA/AppData/app/config" /><ArrowRight :size="14" />
          <input class="input mono" v-model.trim="v.container" placeholder="/config" />
          <label class="check tiny" :title="t('Lecture seule')"><input type="checkbox" v-model="v.ro" />{{ t('lecture seule') }}</label>
          <button class="btn sm icon" @click="s.volumes.splice(i, 1)"><X :size="13" /></button>
        </div>
        <datalist id="cf-folders"><option v-for="f in folders" :key="f" :value="f" /></datalist>
        <button class="btn sm add" @click="s.volumes.push({ host: '/DATA/', container: '', ro: false })"><Plus :size="13" />{{ t('Ajouter un dossier') }}</button>
      </div>
    </section>

    <section>
      <h4><Variable :size="15" />{{ t('Variables d’environnement') }}</h4>
      <div class="rows">
        <div v-for="(e, i) in s.env" :key="'e' + i" class="r env">
          <input class="input mono" v-model.trim="e.key" placeholder="TZ" /><span class="eq">=</span><input class="input mono" v-model="e.value" placeholder="Europe/Paris" />
          <button class="btn sm icon" @click="s.env.splice(i, 1)"><X :size="13" /></button>
        </div>
        <div class="row wrap" style="gap: 6px">
          <button class="btn sm add" @click="s.env.push({ key: '', value: '' })"><Plus :size="13" />{{ t('Ajouter une variable') }}</button>
          <button v-for="q in quickEnv.filter((q) => !s.env.some((e) => e.key === q.key))" :key="q.key" class="btn xs" @click="s.env.push({ ...q })">+ {{ q.key }}</button>
          <button class="btn xs" @click="pasteEnv"><ClipboardPaste :size="12" />{{ t('Coller un .env') }}</button>
        </div>
      </div>
    </section>

    <section>
      <h4><Cpu :size="15" />{{ t('Matériel et ressources') }}</h4>
      <div class="rows">
        <div v-for="(d, i) in s.devices" :key="'d' + i" class="r dev">
          <input class="input mono" v-model.trim="s.devices[i]" list="cf-devices" placeholder="/dev/dri" />
          <button class="btn sm icon" @click="s.devices.splice(i, 1)"><X :size="13" /></button>
        </div>
        <datalist id="cf-devices"><option value="/dev/dri">{{ t('carte graphique Intel / AMD (transcodage)') }}</option><option value="/dev/ttyUSB0" /><option value="/dev/ttyACM0">{{ t('clé Zigbee / Z-Wave') }}</option><option value="/dev/net/tun" /><option value="/dev/fuse" /></datalist>
        <button class="btn sm add" @click="s.devices.push('/dev/')"><Plus :size="13" />{{ t('Ajouter un périphérique') }}</button>
      </div>
      <div class="form cols-2">
        <div class="field"><label>{{ t('Limite de mémoire (Mo, 0 = aucune)') }}</label><input class="input" type="number" min="0" v-model.number="s.memory_mb" /></div>
        <div class="field"><label>{{ t('Limite de processeurs (0 = aucune)') }}</label><input class="input" type="number" min="0" step="0.5" v-model.number="s.cpus" /></div>
        <label class="check"><input type="checkbox" v-model="s.gpus" />{{ t('Cartes graphiques NVIDIA') }}</label>
        <label class="check"><input type="checkbox" v-model="s.privileged" />{{ t('Mode privilégié (accès complet au NAS)') }}</label>
      </div>
      <div v-if="s.privileged" class="notice warn small"><AlertTriangle :size="16" />{{ t('Un conteneur privilégié peut tout faire sur le NAS. À réserver aux applications de confiance qui l’exigent.') }}</div>
    </section>

    <details class="adv">
      <summary>{{ t('Options avancées') }}</summary>
      <div class="form cols-2">
        <div class="field"><label>{{ t('Redémarrage automatique') }}</label>
          <select class="select" v-model="s.restart"><option value="unless-stopped">{{ t('Toujours, sauf si arrêté à la main') }}</option><option value="always">{{ t('Toujours') }}</option><option value="on-failure">{{ t('En cas d’erreur') }}</option><option value="no">{{ t('Jamais') }}</option></select></div>
        <div class="field"><label>{{ t('Utilisateur (UID:GID)') }}</label><input class="input mono" v-model.trim="s.user" placeholder="1000:1000" /></div>
        <div class="field span-2"><label>{{ t('Commande') }}</label><input class="input mono" v-model="s.command" :placeholder="t('celle de l’image')" /></div>
        <div class="field span-2"><label>{{ t('Capacités ajoutées') }}</label><input class="input mono" :value="s.cap_add.join(', ')" @change="(e) => (s.cap_add = e.target.value.split(/[ ,]+/).filter(Boolean))" placeholder="NET_ADMIN, SYS_MODULE" /></div>
      </div>
      <div class="rows">
        <label class="tiny muted">{{ t('Étiquettes (labels)') }}</label>
        <div v-for="(l, i) in s.labels" :key="'l' + i" class="r env">
          <input class="input mono" v-model.trim="l.key" /><span class="eq">=</span><input class="input mono" v-model="l.value" />
          <button class="btn sm icon" @click="s.labels.splice(i, 1)"><X :size="13" /></button>
        </div>
        <button class="btn sm add" @click="s.labels.push({ key: '', value: '' })"><Plus :size="13" />{{ t('Ajouter une étiquette') }}</button>
      </div>
    </details>
  </div>
</template>

<script setup>
import { computed } from 'vue'
import { Box, Network, FolderTree, Variable, Cpu, ArrowRight, X, Plus, AlertTriangle, ClipboardPaste } from 'lucide-vue-next'
import { t } from '../i18n'

const props = defineProps({ spec: Object, networks: Array, appId: String })
const s = props.spec
for (const k of ['env', 'ports', 'volumes', 'devices', 'cap_add', 'labels']) if (!s[k]) s[k] = []
const isKnownNet = computed(() => ['bridge', 'host', 'none', ''].includes(s.network) || (props.networks || []).some((n) => n.Name === s.network))
const folders = computed(() => ['/DATA/AppData/' + (props.appId || s.name || 'app'), '/DATA/Media', '/DATA/Documents', '/DATA/Downloads', '/DATA/Backups', '/DATA'])
const quickEnv = [{ key: 'TZ', value: 'Europe/Paris' }, { key: 'PUID', value: '1000' }, { key: 'PGID', value: '1000' }]
async function pasteEnv() {
  const txt = prompt(t('Collez des lignes CLÉ=valeur :'))
  if (!txt) return
  for (const l of txt.split('\n')) {
    const m = l.trim().match(/^(?:export\s+)?([A-Za-z_][A-Za-z0-9_.]*)\s*=\s*(.*)$/)
    if (!m) continue
    const v = m[2].replace(/^["']|["']$/g, '')
    const ex = s.env.find((e) => e.key === m[1])
    if (ex) ex.value = v
    else s.env.push({ key: m[1], value: v })
  }
}
</script>

<style scoped>
.cf { gap: 14px; }
section { display: flex; flex-direction: column; gap: 8px; padding-bottom: 12px; border-bottom: 1px solid var(--border); }
h4 { display: flex; align-items: center; gap: 6px; margin: 0; }
.rows { display: flex; flex-direction: column; gap: 6px; }
.r { display: grid; gap: 6px; align-items: center; }
.r.ports { grid-template-columns: 1fr 16px 1fr 90px 32px; }
.rhead { display: grid; grid-template-columns: 1fr 16px 1fr 90px 32px; gap: 6px; font-size: 11px; color: var(--muted); }
.r.vols { grid-template-columns: 1.3fr 16px 1fr auto 32px; }
.r.env { grid-template-columns: 1fr 10px 1.5fr 32px; }
.r.dev { grid-template-columns: 1fr 32px; }
.eq { text-align: center; color: var(--muted); }
.add { width: fit-content; }
.btn.xs { padding: 3px 8px; font-size: 11px; height: auto; }
.adv summary { cursor: pointer; color: var(--muted); padding: 4px 0; }
.adv[open] { display: flex; flex-direction: column; gap: 10px; }
@media (max-width: 640px) { .r.ports, .rhead { grid-template-columns: 1fr 12px 1fr 70px 32px; } .r.vols { grid-template-columns: 1fr; } }
</style>

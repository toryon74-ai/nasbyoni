<template>
  <div class="ed">
    <div class="bar">
      <span class="mono tiny muted ellipsis">{{ path }}</span>
      <div class="grow"></div>
      <span v-if="dirty" class="badge warn">{{ t('modifié') }}</span>
      <button class="btn sm primary" :disabled="!dirty || busy" @click="save"><Save :size="14" />{{ t('Enregistrer') }}</button>
    </div>
    <textarea v-model="text" class="area" spellcheck="false" @keydown.ctrl.s.prevent="save" @input="dirty = true"></textarea>
  </div>
</template>

<script setup>
import { onMounted, ref } from 'vue'
import { Save } from 'lucide-vue-next'
import { api } from '../api'
import { toast, toastError } from '../store'
import { t } from '../i18n'

const props = defineProps({ path: String })
const text = ref('')
const dirty = ref(false)
const busy = ref(false)
async function save() {
  busy.value = true
  try { await api.post('/files/write', { path: props.path, content: text.value }); dirty.value = false; toast(t('Enregistré'), 'success') } catch (e) { toastError(e) } finally { busy.value = false }
}
onMounted(async () => {
  try { text.value = (await api.get('/files/read?path=' + encodeURIComponent(props.path))).content } catch (e) { toastError(e) }
})
</script>

<style scoped>
.ed { display: flex; flex-direction: column; height: 100%; }
.bar { display: flex; align-items: center; gap: 8px; padding: 8px 12px; border-bottom: 1px solid var(--border); }
.grow { flex: 1; }
.area { flex: 1; border: none; outline: none; resize: none; padding: 14px; background: rgba(0,0,0,.25); color: var(--text); font-family: var(--mono); font-size: 13px; line-height: 1.55; tab-size: 4; }
</style>

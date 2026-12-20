<template>
  <Teleport to="body">
    <div class="overlay" @pointerdown.self="$emit('close')">
      <div class="modal glass" :style="{ width: width }">
        <div class="mhead">
          <h3>{{ title }}</h3>
          <button class="btn ghost icon sm" @click="$emit('close')"><X :size="16" /></button>
        </div>
        <div class="mbody"><slot /></div>
        <div v-if="$slots.footer" class="mfoot"><slot name="footer" /></div>
      </div>
    </div>
  </Teleport>
</template>

<script setup>
import { X } from 'lucide-vue-next'
defineProps({ title: String, width: { type: String, default: 'min(560px, 96vw)' } })
defineEmits(['close'])
</script>

<style scoped>
.overlay { position: fixed; inset: 0; z-index: 90000; background: rgba(5, 8, 20, 0.5); display: grid; place-items: center; padding: 16px; }
.modal { border-radius: 20px; background: var(--glass-strong); max-height: 92vh; display: flex; flex-direction: column; }
.mhead { display: flex; align-items: center; justify-content: space-between; padding: 16px 18px 10px; }
.mbody { padding: 6px 18px 16px; overflow: auto; display: flex; flex-direction: column; gap: 14px; }
.mfoot { padding: 12px 18px; border-top: 1px solid var(--border); display: flex; justify-content: flex-end; gap: 8px; }
</style>

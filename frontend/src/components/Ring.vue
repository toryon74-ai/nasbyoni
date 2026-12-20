<template>
  <div class="ring">
    <svg viewBox="0 0 64 64" :width="size" :height="size">
      <circle cx="32" cy="32" r="26" fill="none" stroke="currentColor" stroke-opacity=".12" stroke-width="6" />
      <circle cx="32" cy="32" r="26" fill="none" :stroke="color" stroke-width="6" stroke-linecap="round"
        :stroke-dasharray="circ" :stroke-dashoffset="circ * (1 - Math.min(100, value) / 100)" transform="rotate(-90 32 32)" style="transition: stroke-dashoffset .6s" />
      <text x="32" y="36" text-anchor="middle" font-size="13" font-weight="700" fill="currentColor">{{ text ?? Math.round(value) + '%' }}</text>
    </svg>
    <div class="l">{{ label }}</div>
    <div v-if="sub" class="tiny faint">{{ sub }}</div>
  </div>
</template>

<script setup>
defineProps({ value: { type: Number, default: 0 }, label: String, color: String, text: String, sub: String, size: { type: Number, default: 70 } })
const circ = 2 * Math.PI * 26
</script>

<style scoped>
.ring { display: flex; flex-direction: column; align-items: center; gap: 2px; }
.l { font-size: 12px; color: var(--muted); font-weight: 600; }
</style>

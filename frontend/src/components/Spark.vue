<template>
  <svg class="spark" :viewBox="`0 0 ${W} ${H}`" preserveAspectRatio="none" :style="{ height: height + 'px' }">
    <defs>
      <linearGradient :id="gid" x1="0" y1="0" x2="0" y2="1">
        <stop offset="0" :stop-color="color" stop-opacity=".35" />
        <stop offset="1" :stop-color="color" stop-opacity="0" />
      </linearGradient>
    </defs>
    <path v-if="area" :d="area" :fill="`url(#${gid})`" />
    <path v-if="line" :d="line" fill="none" :stroke="color" stroke-width="1.6" vector-effect="non-scaling-stroke" stroke-linejoin="round" />
  </svg>
</template>

<script setup>
import { computed } from 'vue'
const props = defineProps({ points: { type: Array, default: () => [] }, color: { type: String, default: '#7c5cff' }, max: Number, height: { type: Number, default: 46 } })
const W = 300, H = 60
const gid = 'g' + Math.random().toString(36).slice(2)
const coords = computed(() => {
  const p = props.points
  if (p.length < 2) return []
  const m = props.max || Math.max(1, ...p) * 1.15
  return p.map((v, i) => [(i / (p.length - 1)) * W, H - (v / m) * (H - 4) - 2])
})
const line = computed(() => coords.value.map((c, i) => (i ? 'L' : 'M') + c[0].toFixed(1) + ' ' + c[1].toFixed(1)).join(' '))
const area = computed(() => (coords.value.length ? line.value + ` L${W} ${H} L0 ${H} Z` : ''))
</script>

<style scoped>
.spark { width: 100%; display: block; }
</style>

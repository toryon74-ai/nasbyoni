<template>
  <div v-show="!win.minimized" class="window glass" :class="{ max: win.maximized }" :style="style" @pointerdown="focus(win)">
    <div class="titlebar" @pointerdown="startDrag" @dblclick="win.maximized = !win.maximized">
      <div class="app-icon sm tiny-icon" :style="{ background: win.app.color }"><component :is="win.app.icon" :size="14" /></div>
      <span class="title ellipsis">{{ t(win.title) }}</span>
      <div class="controls" @pointerdown.stop>
        <button class="wc" :title="t('Réduire')" @click="win.minimized = true"><Minus :size="14" /></button>
        <button class="wc" :title="t('Agrandir')" @click="win.maximized = !win.maximized"><Maximize2 v-if="!win.maximized" :size="13" /><Minimize2 v-else :size="13" /></button>
        <button class="wc close" :title="t('Fermer')" @click="closeWindow(win)"><X :size="15" /></button>
      </div>
    </div>
    <div class="body">
      <Suspense>
        <component :is="win.app.component" v-bind="win.props" :win="win" />
        <template #fallback><div class="loading"><div class="spinner"></div></div></template>
      </Suspense>
    </div>
    <template v-if="!win.maximized">
      <div class="rs r" @pointerdown.stop="startResize($event, 'r')"></div>
      <div class="rs b" @pointerdown.stop="startResize($event, 'b')"></div>
      <div class="rs rb" @pointerdown.stop="startResize($event, 'rb')"></div>
    </template>
  </div>
</template>

<script setup>
import { computed } from 'vue'
import { Minus, Maximize2, Minimize2, X } from 'lucide-vue-next'
import { focus, closeWindow } from '../store'

const props = defineProps({ win: Object })
const style = computed(() => {
  const w = props.win
  if (w.maximized) return { zIndex: w.z }
  return { left: w.x + 'px', top: w.y + 'px', width: w.w + 'px', height: w.h + 'px', zIndex: w.z }
})

function startDrag(e) {
  const w = props.win
  if (w.maximized || e.button !== 0) return
  const sx = e.clientX - w.x, sy = e.clientY - w.y
  const move = (ev) => {
    w.x = Math.min(Math.max(ev.clientX - sx, -w.w + 120), innerWidth - 120)
    w.y = Math.min(Math.max(ev.clientY - sy, 0), innerHeight - 50)
  }
  const up = () => { removeEventListener('pointermove', move); removeEventListener('pointerup', up) }
  addEventListener('pointermove', move)
  addEventListener('pointerup', up)
}
function startResize(e, dir) {
  const w = props.win
  const sx = e.clientX, sy = e.clientY, sw = w.w, sh = w.h
  const move = (ev) => {
    if (dir.includes('r')) w.w = Math.max(420, sw + ev.clientX - sx)
    if (dir.includes('b')) w.h = Math.max(300, sh + ev.clientY - sy)
  }
  const up = () => { removeEventListener('pointermove', move); removeEventListener('pointerup', up) }
  addEventListener('pointermove', move)
  addEventListener('pointerup', up)
}
</script>

<style scoped>
.window { position: fixed; border-radius: 18px; display: flex; flex-direction: column; overflow: hidden; background: var(--glass-strong); min-width: 320px; }
.window.max { left: 0 !important; top: 56px; width: 100vw; height: calc(100vh - 56px); border-radius: 0; }
.titlebar { height: 44px; flex: none; display: flex; align-items: center; gap: 10px; padding: 0 8px 0 14px; cursor: default; user-select: none; border-bottom: 1px solid var(--border); touch-action: none; }
.tiny-icon { width: 22px; height: 22px; border-radius: 7px; box-shadow: none; }
.title { font-weight: 600; flex: 1; }
.controls { display: flex; gap: 4px; }
.wc { width: 30px; height: 30px; border-radius: 9px; border: none; background: none; color: var(--muted); display: grid; place-items: center; cursor: pointer; }
.wc:hover { background: var(--panel-2); color: var(--text); }
.wc.close:hover { background: var(--danger); color: #fff; }
.body { flex: 1; min-height: 0; overflow: hidden; position: relative; }
.body > :deep(*) { height: 100%; }
.loading { height: 100%; display: grid; place-items: center; }
.rs { position: absolute; z-index: 2; }
.rs.r { right: 0; top: 10px; bottom: 10px; width: 6px; cursor: ew-resize; }
.rs.b { bottom: 0; left: 10px; right: 10px; height: 6px; cursor: ns-resize; }
.rs.rb { right: 0; bottom: 0; width: 16px; height: 16px; cursor: nwse-resize; }
</style>

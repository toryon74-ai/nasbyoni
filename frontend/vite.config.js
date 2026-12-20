import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'

// En développement : l'API tourne sur http://localhost:8080 (NASBYONI_LISTEN=0.0.0.0:8080)
const api = process.env.NASBYONI_API || 'http://localhost:8080'

export default defineConfig({
  plugins: [vue()],
  build: { target: 'esnext', chunkSizeWarningLimit: 2000 },
  optimizeDeps: { esbuildOptions: { target: 'esnext' } },
  server: {
    port: 5173,
    proxy: { '/api': { target: api, ws: true, changeOrigin: true } },
  },
})

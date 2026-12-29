import { defineConfig } from 'vite'
import vue from '@vitejs/plugin-vue'
import tailwindcss from '@tailwindcss/vite'

export default defineConfig({
  plugins: [vue(), tailwindcss()],
  build: {
    rollupOptions: {
      output: {
        manualChunks(id) {
          if (!id.includes('node_modules')) return
          if (
            id.includes('/node_modules/vue/') ||
            id.includes('/node_modules/@vue/') ||
            id.includes('/node_modules/vue-router/') ||
            id.includes('/node_modules/pinia/') ||
            id.includes('/node_modules/@vueuse/')
          ) {
            return 'vue-vendor'
          }
          if (
            id.includes('/node_modules/echarts/') ||
            id.includes('/node_modules/zrender/')
          ) {
            return 'echarts-vendor'
          }
          if (
            id.includes('/node_modules/sigma/') ||
            id.includes('/node_modules/@sigma/') ||
            id.includes('/node_modules/graphology/')
          ) {
            return 'sigma-vendor'
          }
          if (
            id.includes('/node_modules/@lucide/vue/') ||
            id.includes('/node_modules/lucide-vue-next/')
          ) {
            return 'lucide-icons'
          }
        },
      },
    },
  },
  server: {
    port: 5173,
    proxy: {
      '/api/v1': {
        target: 'http://127.0.0.1:8000',
        changeOrigin: true,
      },
    },
  },
})

import ui from '@nuxt/ui/vite';
import vue from '@vitejs/plugin-vue';
import { defineConfig } from 'vite';
export default defineConfig({
  plugins: [vue(), ui({
    router: false,
    dts: false,
    autoImport: false,
    components: false,
    colorMode: false,
    icon: { clientBundle: { scan: { globInclude: ['**/*.vue'] } } },
  })],
  root: 'web',
  base: './',
  server: { host: '127.0.0.1', port: 5173, strictPort: true },
  preview: { host: '127.0.0.1', port: 4173, strictPort: true },
  worker: { format: 'es' },
  build: { outDir: '../dist', emptyOutDir: true, assetsInlineLimit: 0 },
});

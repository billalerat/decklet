import { resolve } from 'node:path';
import tailwindcss from '@tailwindcss/vite';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

const root = resolve(import.meta.dirname, 'src/renderer');

export default defineConfig({
  root,
  resolve: { alias: { '@shared': resolve(import.meta.dirname, 'src/shared') } },
  plugins: [react(), tailwindcss()],
  clearScreen: false, // keeps the messages of cargo visible
  server: { port: 5183, strictPort: true }, // same as `devUrl` in tauri.conf.json
  build: {
    outDir: resolve(import.meta.dirname, 'dist'),
    emptyOutDir: true,
    assetsInlineLimit: 0, // the CSP of the virtual deck refuses data: URLs
    rollupOptions: { input: { editor: resolve(root, 'index.html'), deck: resolve(root, 'deck.html') } },
  },
});

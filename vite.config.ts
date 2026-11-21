import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

// Vite config for Tauri: fixed port and no watching of the Rust folder
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ['**/src-tauri/**'] },
  },
  envPrefix: ['VITE_', 'TAURI_ENV_'],
  build: {
    target: 'chrome105',
    outDir: 'dist',
    sourcemap: false,
  },
});

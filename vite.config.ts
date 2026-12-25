import { defineConfig } from 'vite'
import react from '@vitejs/plugin-react'
export default defineConfig({ plugins: [react()], clearScreen: false, build: { target: 'es2022', chunkSizeWarningLimit: 1200 }, server: { port: 5199, strictPort: true, watch: { ignored: ['**/src-tauri/**'] } } })

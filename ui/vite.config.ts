import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

// serve 同源直出：相对 base，产物不假设部署路径；单页无客户端路由。
export default defineConfig({
  base: './',
  plugins: [react()],
  build: {
    outDir: 'dist',
    assetsInlineLimit: 0,
    sourcemap: false,
    rollupOptions: {
      input: {
        main: 'index.html',
        next: 'next.html',
      },
    },
  },
});

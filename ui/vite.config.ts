import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';

// serve 同源直出：相对 base，产物不假设部署路径；单页无客户端路由。
export default defineConfig({
  base: './',
  plugins: [react()],
  build: {
    // es2022：noVNC 内部使用顶层 await；WKWebView/Chromium 现代版本均支持。
    target: 'es2022',
    outDir: 'dist',
    assetsInlineLimit: 0,
    sourcemap: false,
    rollupOptions: {
      input: {
        main: 'index.html',
        next: 'next.html',
        desktop: 'desktop.html',
        // dev-kit 是开发期组件陈列（DESIGN-SPEC §8 D2）——只在显式
        // BUILD_DEVKIT=1 时进产物，生产 dist 不带它（spec：仅开发模式可达）。
        ...(process.env.BUILD_DEVKIT === '1' ? { 'dev-kit': 'dev-kit.html', 'design-mock': 'design-mock.html' } : {}),
      },
    },
  },
});

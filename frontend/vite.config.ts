/// <reference types="vitest/config" />
import { defineConfig, loadEnv } from 'vite';
import react from '@vitejs/plugin-react';

// `base: './'` keeps asset URLs relative so the bundle works from file://,
// Capacitor's https://localhost, or any sub-path a daemon may serve it from.
export default defineConfig(({ mode }) => {
  const env = loadEnv(mode, process.cwd(), '');
  const target = env.VITE_DEV_PROXY_TARGET;
  return {
    base: './',
    plugins: [
      react({
        babel: {
          plugins: [['babel-plugin-react-compiler', {}]],
        },
      }),
    ],
    server: {
      host: true,
      port: 5173,
      // Same-origin proxy for local development: add a server whose base URL
      // is the dev server origin itself (e.g. http://localhost:5173) and all
      // /api traffic (including the WebSocket) is forwarded to the daemon.
      proxy: target
        ? {
            '/api': {
              target,
              changeOrigin: true,
              ws: true,
              // The daemon rejects cross-origin WebSocket upgrades and unsafe
              // methods. Present proxied requests as same-origin to it.
              configure: (proxy) => {
                const origin = new URL(target).origin;
                proxy.on('proxyReq', (proxyReq) => {
                  if (proxyReq.getHeader('origin')) proxyReq.setHeader('origin', origin);
                });
                proxy.on('proxyReqWs', (proxyReq) => {
                  if (proxyReq.getHeader('origin')) proxyReq.setHeader('origin', origin);
                });
              },
            },
          }
        : undefined,
    },
    build: {
      outDir: 'dist',
      sourcemap: false,
      chunkSizeWarningLimit: 600,
      rollupOptions: {
        output: {
          manualChunks(id) {
            if (!id.includes('node_modules')) return;
            if (id.includes('@xterm/')) return 'xterm';
            if (id.includes('highlight.js') || id.includes('lowlight')) return 'highlight';
            if (
              id.includes('react-markdown') ||
              id.includes('remark-') ||
              id.includes('rehype-') ||
              id.includes('micromark') ||
              id.includes('mdast-') ||
              id.includes('hast-') ||
              id.includes('unist-') ||
              id.includes('unified')
            ) {
              return 'markdown';
            }
            if (id.includes('@capacitor') || id.includes('@aparajita')) return 'capacitor';
            if (id.includes('@noble/')) return 'crypto';
            if (id.includes('lucide-react')) return 'icons';
            if (id.includes('react-dom') || id.includes('/react/')) return 'react';
          },
        },
      },
    },
    test: {
      environment: 'node',
      include: ['src/**/*.test.ts', 'src/**/*.test.tsx'],
    },
  };
});

import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// Proxy the mahcode-server HTTP API and WebSocket multiplexer
// mounted at http://127.0.0.1:4040 during development.
export default defineConfig({
  plugins: [react()],
  resolve: {
    alias: {
      "@": new URL("./src", import.meta.url).pathname,
    },
  },
  server: {
    port: 5173,
    proxy: {
      "/api": {
        target: "http://127.0.0.1:4040",
        changeOrigin: true,
        ws: true,
      },
    },
  },
})

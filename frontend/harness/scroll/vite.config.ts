// Build of the scroll harness: see scripts/measure-transcript-scroll.mjs.
import { fileURLToPath } from 'node:url';
import react from '@vitejs/plugin-react';
import { defineConfig } from 'vite';

export default defineConfig({
  root: fileURLToPath(new URL('.', import.meta.url)),
  base: './',
  plugins: [react({ babel: { plugins: [['babel-plugin-react-compiler', {}]] } })],
  build: { outDir: process.env.HARNESS_OUT, emptyOutDir: true },
});

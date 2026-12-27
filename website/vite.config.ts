import { defineConfig } from 'vite';
import react from '@vitejs/plugin-react';
import { releaseFixture } from './dev/releaseFixture';

export default defineConfig({
  plugins: [react(), releaseFixture(process.env.RELEASE_FIXTURE)],
  appType: 'spa',
});
